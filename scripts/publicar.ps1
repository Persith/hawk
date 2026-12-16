# Publishes a Hawk version as an automatic update: builds the signed installer and creates the release on the
# public Persith/hawk-releases repository with the installer, its .sig and latest.json (the file every installed
# Hawk checks, src-tauri/src/updater.rs). Also uploads Hawk-Setup.exe, a fixed name for the site's download link:
#   https://github.com/Persith/hawk-releases/releases/latest/download/Hawk-Setup.exe
# Needs the private key in %USERPROFILE%\.hawk-chaves\hawk-updater.key (scripts/build.js) and `gh` signed in.
# Usage:
#   powershell -ExecutionPolicy Bypass -File scripts\publicar.ps1 -Versao 2.0.1 -Notas "O que mudou"
#   add -SemBuild to publish the installer already built for that version
param(
  [Parameter(Mandatory)][string]$Versao,
  [Parameter(Mandatory)][string]$Notas,
  [switch]$SemBuild
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
Set-Location $root
if ($Versao -notmatch '^\d+\.\d+\.\d+$') { throw "Versão inválida: $Versao (use 2.0.1)" }
$enc = New-Object Text.UTF8Encoding $false

# the version lives in three files: keep them equal
function Set-Version([string]$file, [string]$pattern, [string]$replacement) {
  $p = Join-Path $root $file
  $t = [IO.File]::ReadAllText($p)
  $n = ([regex]$pattern).Replace($t, $replacement, 1)
  if ($n -ne $t) { [IO.File]::WriteAllText($p, $n, $enc) }
}
Set-Version 'package.json' '"version":\s*"[^"]+"' "`"version`": `"$Versao`""
Set-Version 'src-tauri/tauri.conf.json' '"version":\s*"[^"]+"' "`"version`": `"$Versao`""
Set-Version 'src-tauri/Cargo.toml' '(?m)^version\s*=\s*"[^"]+"' "version = `"$Versao`""

if (-not (Test-Path "$env:USERPROFILE\.hawk-chaves\hawk-updater.key")) { throw 'Falta a chave de atualização em %USERPROFILE%\.hawk-chaves (veja INSTALAR-EM-CASA.md).' }
if (-not $SemBuild) {
  $env:Path = [Environment]::GetEnvironmentVariable('Path', 'User') + ';' + [Environment]::GetEnvironmentVariable('Path', 'Machine')
  npm run instalador
  if ($LASTEXITCODE -ne 0) { throw 'O build falhou.' }
}

$nsis = Join-Path $env:LOCALAPPDATA 'hawk-build\release\bundle\nsis'
$exe = Join-Path $nsis "Hawk_${Versao}_x64-setup.exe"
$sig = "$exe.sig"
if (-not (Test-Path $exe) -or -not (Test-Path $sig)) { throw "Não achei $exe e o .sig (o build assinou?)" }

$out = Join-Path $env:TEMP "hawk-release-$Versao"
New-Item -ItemType Directory -Force $out | Out-Null
$url = "https://github.com/Persith/hawk-releases/releases/download/v$Versao/Hawk_${Versao}_x64-setup.exe"
$signature = (Get-Content $sig -Raw).Trim()
$platforms = [ordered]@{}

# Preserve non-Windows platforms (e.g. linux-x86_64, linux-x86_64-deb) if this version already exists on GitHub
$existingLatest = Join-Path $out 'existing-latest.json'
Remove-Item $existingLatest -Force -ErrorAction SilentlyContinue
$releaseExists = $false
$downloaded = $false
try {
  gh release view "v$Versao" --repo Persith/hawk-releases 2>$null | Out-Null
  if ($LASTEXITCODE -eq 0) {
    $releaseExists = $true
    gh release download "v$Versao" --repo Persith/hawk-releases -p latest.json -O $existingLatest 2>$null | Out-Null
    $downloaded = ($LASTEXITCODE -eq 0) -and (Test-Path $existingLatest)
  }
} catch {}
# the release exists: without its latest.json the Linux entries would be lost, so stop instead
if ($releaseExists -and -not $downloaded) {
  throw "A release v$Versao já existe, mas não deu para baixar o latest.json dela. Nada foi publicado."
}
if ($downloaded) {
  $parsed = Get-Content $existingLatest -Raw | ConvertFrom-Json
  if ($parsed.platforms) {
    foreach ($prop in $parsed.platforms.PSObject.Properties) {
      if (-not $prop.Name.StartsWith('windows-')) {
        $platforms[$prop.Name] = $prop.Value
      }
    }
  }
}

$platforms['windows-x86_64']      = [ordered]@{ signature = $signature; url = $url }
$platforms['windows-x86_64-nsis'] = [ordered]@{ signature = $signature; url = $url }

$latest = [ordered]@{
  version   = $Versao
  notes     = $Notas
  pub_date  = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')
  platforms = $platforms
}
[IO.File]::WriteAllText((Join-Path $out 'latest.json'), ($latest | ConvertTo-Json -Depth 5), $enc)
Copy-Item $exe (Join-Path $out 'Hawk-Setup.exe') -Force

if ($releaseExists) {
  gh release upload "v$Versao" --repo Persith/hawk-releases --clobber `
    $exe $sig (Join-Path $out 'latest.json') (Join-Path $out 'Hawk-Setup.exe')
} else {
  gh release create "v$Versao" --repo Persith/hawk-releases --title "Hawk $Versao" --notes $Notas `
    $exe $sig (Join-Path $out 'latest.json') (Join-Path $out 'Hawk-Setup.exe')
}
if ($LASTEXITCODE -ne 0) { throw 'Não deu para publicar o release no GitHub.' }
"Publicado: Hawk $Versao em https://github.com/Persith/hawk-releases/releases/tag/v$Versao"
