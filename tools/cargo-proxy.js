// dsh-client-shell/tools/cargo-proxy.js
//
// 本地 Cargo 下载代理：绕开本机 schannel TLS 失败（SEC_E_NO_CREDENTIALS）。
// Cargo 配置走 http://127.0.0.1:7891，本代理用 Node 的 TLS（正常）转发到真实源。
//
// 端点：
//   GET /index/config.json          -> http://rsproxy.cn/index/config.json
//   GET /index/{...}                -> http://rsproxy.cn/index/{...}   (sparse index 文件)
//   GET /crates/{crate}/{ver}/download -> https://rsproxy.cn/api/v1/crates/... (跟随重定向)
//
// 用法：node tools/cargo-proxy.js

const http = require('http')
const https = require('https')

const PORT = 7891
const INDEX_BASE = 'http://rsproxy.cn/index/'
const API_BASE = 'https://rsproxy.cn/api/v1/crates/'

function fetchBuffer(url, redirectsLeft = 5) {
  return new Promise((resolve, reject) => {
    const mod = url.startsWith('https:') ? https : http
    const req = mod.get(url, { headers: { 'User-Agent': 'cargo-proxy/1.0' } }, (res) => {
      if ([301, 302, 303, 307, 308].includes(res.statusCode)) {
        res.resume()
        if (redirectsLeft <= 0) return reject(new Error('too many redirects: ' + url))
        const loc = res.headers.location
        if (!loc) return reject(new Error('redirect without location: ' + url))
        const next = new URL(loc, url).toString()
        return fetchBuffer(next, redirectsLeft - 1).then(resolve, reject)
      }
      if (res.statusCode !== 200) {
        res.resume()
        return reject(new Error('HTTP ' + res.statusCode + ' for ' + url))
      }
      const chunks = []
      res.on('data', (c) => chunks.push(c))
      res.on('end', () => resolve(Buffer.concat(chunks)))
    })
    req.on('error', reject)
    req.setTimeout(120000, () => { req.destroy(new Error('timeout: ' + url)) })
  })
}

const server = http.createServer(async (req, res) => {
  const u = new URL(req.url, 'http://127.0.0.1:' + PORT)
  let target = null
  try {
    if (u.pathname === '/index/config.json') {
      target = INDEX_BASE + 'config.json'
    } else if (u.pathname.startsWith('/index/')) {
      // sparse index 文件：/index/3/a/alloc-stdlib 等
      target = INDEX_BASE + u.pathname.slice('/index/'.length)
    } else if (u.pathname.startsWith('/crates/')) {
      // /crates/{crate}/{version}/download
      const m = u.pathname.match(/^\/crates\/([^/]+)\/([^/]+)\/download$/)
      if (!m) return respond(res, 400, 'bad crate path')
      target = API_BASE + encodeURIComponent(m[1]) + '/' + encodeURIComponent(m[2]) + '/download'
    } else {
      return respond(res, 404, 'not found')
    }

    console.log('proxying', target)
    const buf = await fetchBuffer(target)
    res.writeHead(200, {
      'Content-Type': 'application/octet-stream',
      'Content-Length': buf.length,
    })
    res.end(buf)
  } catch (e) {
    console.error('proxy error', e.message)
    respond(res, 502, 'proxy error: ' + e.message)
  }
})

function respond(res, code, msg) {
  res.writeHead(code, { 'Content-Type': 'text/plain' })
  res.end(msg)
}

server.listen(PORT, '127.0.0.1', () => {
  console.log('cargo-proxy listening on http://127.0.0.1:' + PORT)
})
