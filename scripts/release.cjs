const { execSync } = require('child_process')
const fs = require('fs')
const path = require('path')

const root = path.join(__dirname, '..')
const conf = JSON.parse(fs.readFileSync(path.join(root, 'src-tauri', 'tauri.conf.json'), 'utf8'))
const version = conf.version
const tag = `v${version}`
const repo = 'yokyznt/myk'
const keyFile = process.env.MYK_UPDATER_KEY || 'D:/Trabajos/APKs/Myk-PC/llaves/updater.key'
const outPc = 'D:/Trabajos/APKs/Myk-PC'
const notes = process.argv.slice(2).join(' ').trim() || `Myk ${version}`

const run = (cmd, opts = {}) => execSync(cmd, { cwd: root, stdio: 'inherit', ...opts })

if (process.env.MYK_SKIP_BUILD !== '1') {
  const env = { ...process.env, TAURI_SIGNING_PRIVATE_KEY: fs.readFileSync(keyFile, 'utf8').trim(), TAURI_SIGNING_PRIVATE_KEY_PASSWORD: '' }
  run('npx tauri build', { env })
}

const nsis = path.join(root, 'src-tauri', 'target', 'release', 'bundle', 'nsis')
const exeName = `Myk_${version}_x64-setup.exe`
const exe = path.join(nsis, exeName)
const sig = fs.readFileSync(`${exe}.sig`, 'utf8').trim()
fs.mkdirSync(outPc, { recursive: true })
fs.copyFileSync(exe, path.join(outPc, exeName))

const latest = {
  version,
  notes,
  pub_date: new Date().toISOString(),
  platforms: { 'windows-x86_64': { signature: sig, url: `https://github.com/${repo}/releases/download/${tag}/${exeName}` } }
}
const latestFile = path.join(nsis, 'latest.json')
fs.writeFileSync(latestFile, JSON.stringify(latest, null, 2))
const bodyFile = path.join(nsis, 'release-notes.md')
fs.writeFileSync(bodyFile, `${notes}\n\nBaja \`${exeName}\` y ábrelo. Las siguientes versiones se instalan solas.`)

const files = [exe, `${exe}.sig`, latestFile].map((f) => `"${f}"`).join(' ')
let existe = true
try {
  execSync(`gh release view ${tag} --repo ${repo}`, { cwd: root, stdio: 'ignore' })
} catch {
  existe = false
}
if (existe) run(`gh release upload ${tag} ${files} --clobber --repo ${repo}`)
else run(`gh release create ${tag} ${files} --repo ${repo} --title "Myk ${version}" --notes-file "${bodyFile}" --latest`)
run(`node D:/Trabajos/APKs/_comun/publicar.js myk "${exe}" --version ${version} --nombre Myk --notas "${notes.replace(/"/g, '')}" --args "/S"`)
console.log(`https://github.com/${repo}/releases/tag/${tag}`)
