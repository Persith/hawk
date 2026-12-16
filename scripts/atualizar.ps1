# "npm run atualizar" or double-click scripts\atualizar.cmd: brings this PC up to date with GitHub and installs it.
#   1. git pull (the installer in GitHub comes along: it is always rebuilt before a push)
#   2. npm install, when package.json / package-lock.json changed
#   3. a new "Instalação Hawk.exe" from the code, when the code is newer than the installer and this PC has Rust
#   4. installs it over the running Hawk (scripts\reinstalar.cmd) and removes what the old Electron Hawk left behind
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)
$installer = Get-ChildItem -Filter 'Instala*Hawk.exe' | Select-Object -First 1
function Step($t) { Write-Host ""; Write-Host "== $t" -ForegroundColor Cyan }

Step 'Puxando as últimas alterações do GitHub'
# a rebuilt installer is the only local change that would block the pull: GitHub's copy replaces it
$changed = @(git status --porcelain)
if ($installer -and $changed.Count -gt 0 -and @($changed | Where-Object { $_ -notmatch 'Instala.*Hawk\.exe' }).Count -eq 0) {
  git checkout -- $installer.Name
}
# the repository's address (GitHub also redirects an older one, but this keeps it exact)
$repo = 'https://github.com/Persith/hawk.git'
if ((git remote get-url origin) -ne $repo) { git remote set-url origin $repo }
$before = git rev-parse HEAD
git pull
if ($LASTEXITCODE -ne 0) { throw 'git pull falhou (veja a mensagem acima). Nada foi instalado.' }
$after = git rev-parse HEAD
if ($before -eq $after) { Write-Host 'Já estava em dia com o GitHub.' } else { git log --oneline "$before..$after" }

if (-not (Test-Path node_modules) -or ($before -ne $after -and (git diff --name-only $before $after -- package.json package-lock.json))) {
  Step 'Instalando as dependências (npm install)'
  npm install
  if ($LASTEXITCODE -ne 0) { throw 'npm install falhou.' }
}

# the installer is older than the code (someone pushed code without rebuilding it): build it here, if possible
$codeTime = [int64](git log -1 --format=%ct -- ui src-tauri package.json)
$instTime = [int64](git log -1 --format=%ct -- $installer.Name)
$hasRust = [bool](Get-Command cargo -ErrorAction SilentlyContinue) -or (Test-Path "$env:USERPROFILE\.cargo\bin\cargo.exe")
$dirty = @(git status --porcelain -- ui src-tauri).Count -gt 0
if (($codeTime -gt $instTime -or $dirty) -and $hasRust) {
  Step 'Gerando um instalador novo a partir do código'
  npm run instalador
  if ($LASTEXITCODE -ne 0) { throw 'A compilação falhou. Nada foi instalado.' }
} elseif ($codeTime -gt $instTime) {
  Write-Host 'Aviso: o código é mais novo que o instalador, mas este PC não tem Rust para gerar outro. Instalando o do GitHub.' -ForegroundColor Yellow
} else {
  Write-Host 'O instalador do GitHub já tem as últimas alterações.'
}

Step 'Instalando o Hawk'
# leftovers of the old Electron Hawk (its build folder); a file held open by another program stays for next time
if (Test-Path dist) { Remove-Item dist -Recurse -Force -ErrorAction SilentlyContinue }
& "$PSScriptRoot\reinstalar.cmd"
Start-Sleep 2
if (Get-Process hawk -ErrorAction SilentlyContinue) { Write-Host 'Pronto: o Hawk foi atualizado e está rodando.' -ForegroundColor Green }
else { Write-Host 'O instalador rodou, mas o Hawk não abriu. Veja scripts\reinstalar.log.' -ForegroundColor Yellow }

# the dongle scan (Havit, Redragon, Attack Shark on the work PC) has not been run yet: remind it
if (-not (Test-Path "$PSScriptRoot\scan-dongles-resultado.txt")) {
  Write-Host ''
  Write-Host 'LEMBRETE: rode o scan dos dongles neste PC (scripts\scan-dongles.cmd, dois cliques).' -ForegroundColor Magenta
  Write-Host '  Ele só lê os fones / teclados / mouses sem fio (Havit, Redragon, Attack Shark) para o Hawk aprender a' -ForegroundColor Magenta
  Write-Host '  bateria deles. Depois faça git push e peça ao Claude para adicionar os aparelhos.' -ForegroundColor Magenta
}
