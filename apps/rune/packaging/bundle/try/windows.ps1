# One published Dray for Windows, installed clean and updated into the Beta that
# is out, from the real feed and through the app's own button. It runs on one of
# GitHub's runners alone, which is thrown away: it installs Dray for real.
#
#   windows.ps1 -Case beta|setup|msi -Shots <folder>
#   windows.ps1 -Case stable-msi -Msi <folder> -Shots <folder>
#   windows.ps1 -Case setup|msi -Built <folder> -Shots <folder>
#   windows.ps1 -Case beta|setup|msi -OnBeta -Built <folder> -Shots <folder>
#
# beta: this app's last Beta. setup: today's app by its setup .exe, put on Beta
# in its settings. msi: the same by its MSI, which Beta has none of, so it is to
# stay as it is. stable-msi: today's app by its MSI and left on Stable, into the
# MSI in <folder>, a stable Rune no feed offers yet: so this does what that
# app's updater does from the press on, and not the finding and fetching.
# With -Built, what two runs of release-rune.yml made, the last 1.0.0-beta.N in
# <folder>\beta and the stable version in <folder>\new, today's app stays on
# Stable, which offers the second from this machine: its own feed, files and
# signatures over the real addresses, both hosts being taken over here. -OnBeta is
# a reader on Beta, whose beta.json has the first: from there the app is to find
# the second by itself, while Stable still has today's app. For Windows PowerShell 5.1, which has UI Automation and Windows' own text reading.
# ASCII only: 5.1 reads a file with no mark as ANSI.
param(
  [Parameter(Mandatory)][ValidateSet('beta', 'setup', 'msi', 'stable-msi')][string]$Case,
  [Parameter(Mandatory)][string]$Shots,
  [string]$Msi,
  [string]$Built,
  [switch]$OnBeta
)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
if ($env:RUNNER_ENVIRONMENT -ne 'github-hosted') { throw 'only on a runner of GitHub''s, which is thrown away' }

# With this file here, only the setup is tried: from today's app on Stable, and
# from 1.0.0-beta.4 on Beta, each on two runners.
$only = Test-Path "$PSScriptRoot\setup-alone"
if ($only) { $Case = if ($OnBeta) { 'beta' } else { 'setup' } }
# With this file here, that is asked instead, on every one of the runners.
if (Test-Path "$PSScriptRoot\wait") { & "$PSScriptRoot\windows-wait.ps1" -Built $Built -Shots $Shots -Only $(if ($OnBeta) { 'waits' } else { 'released' }); exit $LASTEXITCODE }

$from = @{
  beta  = @{ version = '1.0.0-beta.3'; url = 'https://downloads.drayhq.com/rune-v1.0.0-beta.3/Dray_1.0.0-beta.3_x64-setup.exe'; sha = 'dc065d5732208cb8ecf192dcfa8e51bcb251eed86388e0dde3d5f6e9f6c2c732' }
  setup = @{ version = '0.52.3'; url = 'https://downloads.drayhq.com/v0.52.3/Dray_0.52.3_x64-setup.exe'; sha = 'b3addf54bea2d79d488569d8d854d64c58f00fe6e43de9795634a04744609596' }
  msi   = @{ version = '0.52.3'; url = 'https://downloads.drayhq.com/v0.52.3/Dray_0.52.3_x64_en-US.msi'; sha = '084a93ff4c9c0f3de9fc099bfa5cdc37f51f969c8d8d49289e296b2795084caa' }
}[$Case -replace '^stable-', '']
if ($only -and $OnBeta) {
  $one = Get-ChildItem "$Built\beta" -Recurse -Filter '*-setup.exe' | Select-Object -First 1
  $from = @{ version = [regex]::Match($one.Name, '^Dray_(.+)_x64').Groups[1].Value; file = $one.FullName }
}
$imitated = $Case -eq 'stable-msi'
$stable = $imitated -or ($Built -and -not $OnBeta)
# An MSI on Beta, which has none, so that reader is to stay where they are.
$kept = $Case -eq 'msi' -and -not $Built
$old = $Case -ne 'beta'
$dray = Join-Path $env:USERPROFILE '.dray'
$profileDir = Join-Path $env:LOCALAPPDATA 'com.yogesh.dray\EBWebView\Default'
$helper = Join-Path $PSScriptRoot 'windows.mjs'
$title = 'Made before the update'
$work = Join-Path $env:RUNNER_TEMP 'try'
New-Item -ItemType Directory -Force $work, $Shots | Out-Null
$Shots = (Resolve-Path $Shots).Path
$env:TRY_MODULES = $work
$env:DRAY_NO_ANALYTICS = '1'

Add-Type -AssemblyName System.Windows.Forms, System.Drawing, UIAutomationClient, UIAutomationTypes
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class Win {
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr w);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, uint d, UIntPtr e);
  [DllImport("user32.dll")] public static extern void keybd_event(byte k, byte s, uint f, UIntPtr e);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr w, uint m, IntPtr a, IntPtr b);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr w, out Rect r);
  public struct Rect { public int Left, Top, Right, Bottom; }
}
'@

$checks = New-Object System.Collections.ArrayList
function Say([string]$text) { Write-Host ''; Write-Host "== $text" }
function Check([string]$what, [bool]$ok, [string]$seen = '') {
  [void]$checks.Add([pscustomobject]@{ what = $what; ok = $ok; seen = $seen })
  Write-Host ("{0}  {1}  {2}" -f $(if ($ok) { 'PASS' } else { 'FAIL' }), $what, $seen)
}
$script:n = 0
function Shot([string]$name) {
  $script:n++
  try {
    $all = [System.Windows.Forms.SystemInformation]::VirtualScreen
    $to = New-Object System.Drawing.Bitmap $all.Width, $all.Height
    $pen = [System.Drawing.Graphics]::FromImage($to)
    $pen.CopyFromScreen($all.Location, [System.Drawing.Point]::Empty, $all.Size)
    $to.Save((Join-Path $Shots ('{0:00}-{1}.png' -f $script:n, $name)))
    $pen.Dispose(); $to.Dispose()
  } catch { Write-Host "no screenshot ${name}: $_" }
}
function Within([double]$seconds, [scriptblock]$test) {
  $end = (Get-Date).AddSeconds($seconds)
  do {
    try { $r = & $test; if ($r) { return $r } } catch { $script:lastError = $_ }
    Start-Sleep -Milliseconds 250
  } while ((Get-Date) -lt $end)
  return $null
}
# node and npm write their notices to stderr, which 5.1 would stop on.
function Run([string]$exe, [string[]]$with) {
  $ErrorActionPreference = 'Continue'
  $out = & $exe @with 2>&1 | ForEach-Object { "$_" }
  $script:code = $LASTEXITCODE
  return ($out -join "`n")
}
# 5.1 drops the quotes inside an argument unless they are escaped.
function Helper([string[]]$with) {
  $said = Run 'node.exe' (@('--no-warnings', $helper) + ($with | ForEach-Object { $_ -replace '"', '\"' }))
  if ($script:code) { throw "windows.mjs $($with[0]): $said" }
  return $said
}
function Server([string]$cmd, [string]$with = '{}') { return Helper @('call', $dray, $cmd, $with) }

# --- What of Dray is on the machine
# 5.1 gives a lone object of these no Count: always ask as @(...).

function Programs {
  $setup = '(?i)^(dray.*|msiexec\.exe)$'
  Get-CimInstance Win32_Process | Where-Object { $_.Name -match $setup -and $_.CommandLine -notmatch '\\msiexec\.exe" /V|msiexec\.exe /V' } |
    Select-Object ProcessId, Name, CreationDate, ExecutablePath, CommandLine
}
function Windows { @(Get-Process dray-app -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowHandle -ne 0 }) }
function Servers { @(Programs | Where-Object { $_.Name -eq 'dray-app.exe' -and $_.CommandLine -match '--serve' }) }
function Installed {
  $in = 'HKCU:', 'HKLM:' | ForEach-Object { "$_\Software\Microsoft\Windows\CurrentVersion\Uninstall\*"; "$_\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*" }
  @(Get-ItemProperty $in -ErrorAction SilentlyContinue | Where-Object { $_.PSObject.Properties['DisplayName'] -and $_.DisplayName -match '^Dray' } |
    Select-Object DisplayName, DisplayVersion, InstallLocation, PSPath)
}
function Shortcuts {
  $shell = New-Object -ComObject WScript.Shell
  $menus = "$env:APPDATA\Microsoft\Windows\Start Menu", "$env:ProgramData\Microsoft\Windows\Start Menu"
  @(Get-ChildItem $menus -Recurse -Filter '*.lnk' -ErrorAction SilentlyContinue | ForEach-Object {
      [pscustomobject]@{ file = $_.FullName; target = $shell.CreateShortcut($_.FullName).TargetPath }
    } | Where-Object { (Split-Path $_.file -Leaf) -match 'Dray' -or $_.target -match '\\dray' })
}
# An MSI's shortcut names no target a script can read, so the folder is asked too.
function Folder {
  @("$env:LOCALAPPDATA\Dray", "$env:ProgramFiles\Dray") | Where-Object { Test-Path "$_\dray-app.exe" } | Select-Object -First 1
}

# --- Reading and pressing what is on screen

$cache = New-Object System.Windows.Automation.CacheRequest
foreach ($p in 'NameProperty', 'BoundingRectangleProperty', 'IsOffscreenProperty', 'ControlTypeProperty') {
  $cache.Add([System.Windows.Automation.AutomationElement]::$p)
}
$cache.Add([System.Windows.Automation.InvokePattern]::Pattern)
function Elements {
  $w = Windows | Select-Object -First 1
  if (-not $w) { return @() }
  $held = $cache.Activate()
  try {
    $root = [System.Windows.Automation.AutomationElement]::FromHandle($w.MainWindowHandle)
    $all = $root.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
  } finally { $held.Dispose() }
  foreach ($e in $all) {
    $box = $e.Cached.BoundingRectangle
    if ($e.Cached.Name -and -not $box.IsEmpty -and $box.Width -gt 0) {
      [pscustomobject]@{ name = $e.Cached.Name; type = $e.Cached.ControlType.ProgrammaticName -replace 'ControlType\.', ''; box = $box; off = $e.Cached.IsOffscreen; el = $e }
    }
  }
}
# The first on screen whose name is like $name, a control before the words in it.
function Find([string]$name) {
  $hits = @(Elements | Where-Object { $_.name -like $name -and -not $_.off })
  $pressed = @($hits | Where-Object { $_.type -notin 'Text', 'Group', 'Pane', 'Document', 'Window', 'Image' })
  return @($pressed + $hits)[0]
}
function Names([string]$to) { @(Elements | ForEach-Object { "$($_.type)`t$($_.off)`t$([int]$_.box.X),$([int]$_.box.Y)`t$($_.name)" }) | Set-Content -Encoding UTF8 (Join-Path $Shots $to) }
function Front {
  $w = Windows | Select-Object -First 1
  if (-not $w -or [Win]::GetForegroundWindow() -eq $w.MainWindowHandle) { return }
  # Windows lets only whoever had the last key bring a window forward.
  [Win]::keybd_event(0x12, 0, 0, [UIntPtr]::Zero); [Win]::keybd_event(0x12, 0, 2, [UIntPtr]::Zero)
  [void][Win]::SetForegroundWindow($w.MainWindowHandle)
  Start-Sleep -Milliseconds 400
}
function Click([int]$x, [int]$y) {
  [void][Win]::SetCursorPos($x, $y); Start-Sleep -Milliseconds 200
  [Win]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 60
  [Win]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
}
function Press([string]$name, [double]$seconds = 20) {
  Front
  $it = Within $seconds { Find $name }
  if (-not $it) { Names "names-without-$($name -replace '\W', '').txt"; Shot 'not-found'; throw "nothing on screen is named '$name'" }
  Write-Host "press: $($it.type) '$($it.name)' at $([int]$it.box.X),$([int]$it.box.Y)"
  Click ([int]($it.box.X + $it.box.Width / 2)) ([int]($it.box.Y + $it.box.Height / 2))
}
function Keys([string]$keys) { Front; [System.Windows.Forms.SendKeys]::SendWait($keys); Start-Sleep -Milliseconds 800 }

# --- Opening and closing it, as a reader does

# From the Start menu. Answers how long the window took, and until it drew words.
function Open([double]$seconds = 90) {
  $link = Shortcuts | Select-Object -First 1
  if (-not $link) { throw 'no Dray in the Start menu' }
  $began = Get-Date
  Start-Process explorer.exe -ArgumentList "`"$($link.file)`""
  if (-not (Within $seconds { @(Windows).Count })) { Shot 'no-window'; throw 'no window opened' }
  $window = ((Get-Date) - $began).TotalSeconds
  $drawn = Within 60 { @(Elements | Where-Object { $_.type -ne 'TitleBar' }).Count -gt 5 }
  $words = if ($drawn) { ((Get-Date) - $began).TotalSeconds } else { -1 }
  Write-Host ('opened: window {0:0.0}s, words {1:0.0}s' -f $window, $words)
  return [pscustomobject]@{ window = $window; words = $words }
}
function Quit {
  $w = Windows | Select-Object -First 1
  if (-not $w) { return }
  Front
  [void][Win]::PostMessage($w.MainWindowHandle, 0x10, [IntPtr]::Zero, [IntPtr]::Zero)
  # It asks first, but not from the pages before sign-in.
  $gone = Within 3 { -not (Get-Process -Id $w.Id -ErrorAction SilentlyContinue) }
  if (-not $gone) { Press 'Quit' 15 }
  if (-not (Within 30 { -not (Get-Process -Id $w.Id -ErrorAction SilentlyContinue) })) { Shot 'did-not-quit'; throw 'the app did not quit' }
}
function About([string]$shot) {
  # What's New lies over the last of Settings' tabs.
  if (Find 'Dismiss') { Press 'Dismiss'; Start-Sleep 1 }
  Keys '^,'
  if (-not (Within 8 { Find 'About' })) { Press 'Settings' }
  Press 'About'
  [void](Within 15 { Find 'Beta updates' })
  Start-Sleep -Seconds 1
  Shot $shot
  Names "$shot.txt"
}
function SessionRow {
  $said = Run (Join-Path (Folder) 'dray-cli.exe') @('session', 'ls', '--all', '--json')
  if ($script:code) { throw "dray-cli session ls: $said" }
  # Assigned first: 5.1 hands a JSON array on as one thing.
  $all = $said | ConvertFrom-Json
  return $all | Where-Object { $_.title -eq $title } | Select-Object -First 1
}
function Prefs { Get-Content (Join-Path $dray 'rune-ui.json') -Raw -Encoding UTF8 | ConvertFrom-Json }
function Pref([string]$key) { $p = Prefs; if ($p.PSObject.Properties[$key]) { return $p.$key } }

# What 0.52.3 does once Restart to update is pressed (launchd::stop, then
# tauri-plugin-updater 2.14.1's install_inner): its server is killed with all it
# started, the fetched MSI is run through the shell, and the app ends.
function Install-AsUpdater([string]$msi, [string]$version) {
  $folder = Join-Path $env:TEMP "Dray-$version-updater-try"
  New-Item -ItemType Directory -Force $folder | Out-Null
  $file = Join-Path $folder "Dray-$version-installer.msi"
  Copy-Item $msi $file
  $app = @(Windows)[0].Id
  [void](Run 'taskkill.exe' @('/T', '/F', '/PID', "$(@(Servers)[0].ProcessId)"))
  $with = "/i `"$file`" /passive /promptrestart AUTOLAUNCHAPP=True LAUNCHAPPARGS=`"`""
  Write-Host "$env:SYSTEMROOT\System32\msiexec.exe $with"
  # UseShellExecute is ShellExecuteW, with the one string as it is.
  $start = New-Object System.Diagnostics.ProcessStartInfo "$env:SYSTEMROOT\System32\msiexec.exe", $with
  $start.UseShellExecute = $true
  $script:installer = [System.Diagnostics.Process]::Start($start)
  Stop-Process -Id $app -Force
}

# The feeds' host and the downloads' host, here: what $Built holds is on Stable.
function Take-Over {
  $site = Join-Path $work 'site'; $certs = Join-Path $work 'certs'
  $feeds = "$site\monorepo-labs.github.io\dray"
  New-Item -ItemType Directory -Force $feeds, $certs | Out-Null
  foreach ($f in 'stable', 'cli-stable', 'cli-beta') { Invoke-WebRequest "https://monorepo-labs.github.io/dray/$f.json" -OutFile "$feeds\$f.json" -UseBasicParsing }
  $versions = foreach ($one in 'beta', 'new') {
    $file = (Get-ChildItem "$Built\$one" -Recurse -Filter 'beta.json' | Select-Object -First 1).FullName
    $made = Get-Content $file -Raw -Encoding UTF8 | ConvertFrom-Json
    Copy-Item $file "$feeds\$(if ($one -eq 'beta') { 'beta' } else { 'rune-beta' }).json"
    $files = "$site\downloads.drayhq.com\rune-v$($made.version)"
    New-Item -ItemType Directory -Force $files | Out-Null
    Get-ChildItem "$Built\$one" -Recurse -File | Where-Object { $_.Name -like '*-setup.exe' -or $_.Name -like '*.msi' } | Copy-Item -Destination $files
    $made.version
  }
  if (-not $OnBeta) {
    # As rune-stable.yml writes it, notes and all.
    $made.notes = "### New`n`n- **A title.** And ``more``."
    [System.IO.File]::WriteAllText("$feeds\stable.json", ($made | ConvertTo-Json -Depth 10))
  }
  $asks = if ($OnBeta) { 'beta' } else { 'stable' }
  $offers = if ($OnBeta) { $versions[0] } else { $versions[1] }
  $ssl = "$env:ProgramFiles\Git\usr\bin\openssl.exe"
  "[req]`ndistinguished_name=d`n[d]`n[ca]`nbasicConstraints=critical,CA:TRUE`nkeyUsage=critical,keyCertSign,cRLSign`nsubjectKeyIdentifier=hash`n" | Set-Content -Encoding ASCII "$certs\ca.conf"
  "subjectAltName=DNS:monorepo-labs.github.io,DNS:downloads.drayhq.com`nextendedKeyUsage=serverAuth`nbasicConstraints=CA:FALSE`n" | Set-Content -Encoding ASCII "$certs\site.ext"
  [void](Run $ssl @('req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-days', '30', '-keyout', "$certs\ca.key", '-out', "$certs\ca.crt", '-subj', '/CN=Dray try', '-config', "$certs\ca.conf", '-extensions', 'ca'))
  [void](Run $ssl @('req', '-newkey', 'rsa:2048', '-nodes', '-keyout', "$certs\site.key", '-out', "$certs\site.csr", '-subj', '/CN=dray-try', '-config', "$certs\ca.conf"))
  Write-Host (Run $ssl @('x509', '-req', '-in', "$certs\site.csr", '-CA', "$certs\ca.crt", '-CAkey', "$certs\ca.key", '-CAcreateserial', '-days', '30', '-extfile', "$certs\site.ext", '-out', "$certs\site.crt"))
  if ($script:code) { throw 'no certificate' }
  Import-Certificate "$certs\ca.crt" -CertStoreLocation Cert:\LocalMachine\Root | Out-Null
  Add-Content "$env:SYSTEMROOT\System32\drivers\etc\hosts" "`r`n127.0.0.1 monorepo-labs.github.io`r`n127.0.0.1 downloads.drayhq.com"
  $script:asked = Join-Path $Shots 'requests.log'
  New-Item -ItemType File -Force $script:asked | Out-Null
  $script:host443 = Start-Process python.exe -ArgumentList "`"$PSScriptRoot\serve.py`" `"$site`" `"$certs`" `"$script:asked`"" -WindowStyle Hidden -PassThru -RedirectStandardError "$Shots\serve.log"
  # Not Invoke-RestMethod: this process still has a connection open to the real one.
  $got = Within 20 { & curl.exe -sf --ssl-no-revoke "https://monorepo-labs.github.io/dray/$asks.json" | Out-String | ConvertFrom-Json }
  if (-not $got -or $got.version -ne $offers) { throw "our own feed does not answer: $script:lastError" }
  Write-Host "$asks.json is this machine's own, and offers $offers"
  if ($OnBeta) { return $versions } else { return $versions[1] }
}

# What's New sits over the row with the button until it is dismissed.
function Clear-News {
  if (Within 5 { Find 'Dismiss' }) { Shot 'news'; Press 'Dismiss'; Start-Sleep 1 }
}
# This app's button is named without the version, so there it is the file fetched.
function Names-It($offer, [string]$to) {
  if (-not $offer) { return $false }
  return $offer.name -like "*$to*" -or ($Built -and [bool](Get-Content $script:asked | Where-Object { $_ -like "*/rune-v$to/*" }))
}

# Into the version on the way, by the app's own button.
function Hop([string]$to) {
  Say "into $to on the way"
  $offer = Within 300 { Find '*Restart to update*' }
  Clear-News
  Shot 'hop-offered'
  if (-not (Names-It $offer $to)) { throw "$to is not offered: $($offer.name)" }
  $ids = @(Programs | Where-Object { $_.Name -eq 'dray-app.exe' } | ForEach-Object { $_.ProcessId })
  $pressed = Get-Date
  Press '*Restart to update*'
  $new = Within 180 { Windows | Where-Object { $_.Id -notin $ids } | Select-Object -First 1 }
  if (-not $new) { throw "$to did not open by itself" }
  Check "$to is offered, goes in and opens again by itself" $true ('{0:0}s after the press' -f ((Get-Date) - $pressed).TotalSeconds)
  Start-Sleep 5
  Shot 'hop-updated'
  $is = @(Installed)
  Check "one Dray in installed apps on the way" ($is.Count -eq 1) (($is | ForEach-Object { "$($_.DisplayName) $($_.DisplayVersion)" }) -join '; ')
  Check 'on the way it is still on Beta' ([bool](Within 30 { (Pref 'ade.updateChannel') -eq 'beta' })) "$(Pref 'ade.updateChannel')"
}

# --- The run

function Try-Update {
  Say "a machine with no Dray, and what the test needs"
  try { Set-DisplayResolution -Width 1920 -Height 1080 -Force | Out-Null } catch { Write-Host "the screen stays as it is: $_" }
  Start-Sleep 2
  if ((Folder) -or (Test-Path $dray) -or @(Installed).Count) { throw 'Dray is on this machine already' }
  # Analytics off for what the installer opens too: Explorer hears of this.
  [Environment]::SetEnvironmentVariable('DRAY_NO_ANALYTICS', '1', 'User')
  Write-Host (Run 'npm.cmd' @('install', '--prefix', $work, '--no-audit', '--no-fund', '--ignore-scripts', 'classic-level@3.0.0'))
  if ($script:code) { throw 'npm install classic-level' }
  # A real agent, signed in to nothing: its one turn ends saying so.
  Write-Host (Run 'npm.cmd' @('install', '-g', '--no-audit', '--no-fund', '@anthropic-ai/claude-code@2.1.358'))
  if ($script:code) { throw 'npm install claude-code' }
  $project = Join-Path $env:USERPROFILE 'try-project'
  New-Item -ItemType Directory $project | Out-Null
  [void](Run 'git.exe' @('-C', $project, 'init', '-q'))
  [void](Run 'git.exe' @('-C', $project, '-c', 'user.name=try', '-c', 'user.email=try@example.com', 'commit', '-q', '--allow-empty', '-m', 'init'))
  $feed = Invoke-RestMethod 'https://monorepo-labs.github.io/dray/beta.json'
  $to = $feed.version
  if ($imitated) {
    $next = Get-ChildItem $Msi -Recurse -Filter '*.msi' | Select-Object -First 1
    $to = [regex]::Match($next.Name, '^Dray_([^_]+)_').Groups[1].Value
    Write-Host "to update into: $($next.Name), $((Get-FileHash $next.FullName).Hash)"
  }
  Write-Host "the live Beta feed offers $($feed.version), for Windows: $(@($feed.platforms.PSObject.Properties.Name | Where-Object { $_ -like 'windows*' }) -join ', ')"
  (New-Object -ComObject Shell.Application).MinimizeAll()

  Say "install $($from.version), from $(if ($from.file) { $from.file } else { $from.url })"
  if ($from.file) { $file = $from.file }
  else {
    $file = Join-Path $work ($from.url -split '/')[-1]
    Invoke-WebRequest $from.url -OutFile $file -UseBasicParsing
    $sum = (Get-FileHash $file -Algorithm SHA256).Hash.ToLower()
    if ($sum -ne $from.sha) { throw "not the published file: $sum" }
  }
  if ($Built) { $path = @(Take-Over); $to = $path[-1] }
  # Its own pages with nobody to press Next: /P and /passive show the progress alone.
  if ($Case -like '*msi') { $p = Start-Process msiexec.exe -ArgumentList '/i', "`"$file`"", '/passive', '/norestart' -PassThru -Wait }
  else { $p = Start-Process $file -ArgumentList '/P' -PassThru -Wait }
  if ($p.ExitCode) { throw "the installer ended with $($p.ExitCode)" }
  $dir = Folder
  Write-Host "installed in $dir"
  Installed | Format-List | Out-String | Write-Host
  Shortcuts | Format-List | Out-String | Write-Host

  Say 'first opening'
  [void](Open)
  if (-not (Within 60 { Test-Path "$dray\serve-port" })) { throw 'the app started no server' }
  Start-Sleep 12
  Shot 'first-opening'
  Names 'first-opening.txt'
  # Onboarding ends only with a signed-in agent and GitHub, which a runner has
  # none of. So it is marked done, with sign-in skipped, while the app is closed.
  Quit
  if ($old) {
    [void](Within 20 { -not (Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe'" | Where-Object { $_.CommandLine -match 'com\.yogesh\.dray' }) })
    $stores = Helper @('store', $profileDir, 'dray.onboarded=1', 'dray.signInSkipped=1', 'ade.changelogSeen="0.52.3"')
    Write-Host "today's app keeps its settings in: $stores"
  } else {
    $ui = "$dray\rune-ui.json"
    $now = if (Test-Path $ui) { Prefs } else { [pscustomobject]@{} }
    @{ 'dray.onboarded' = '1'; 'dray.signInSkipped' = '1'; 'ade.changelogSeen' = '0.52.3'; 'ade.changelogSeenOwn' = $from.version }.GetEnumerator() |
      ForEach-Object { $now | Add-Member -Force -NotePropertyName $_.Key -NotePropertyValue $_.Value }
    [System.IO.File]::WriteAllText($ui, ($now | ConvertTo-Json -Depth 30 -Compress))
  }

  Say 'a project, a session and settings of the reader''s'
  $first = Open
  Start-Sleep 6
  Shot 'opened-before'
  Names 'opened-before.txt'
  Write-Host (Server 'set_analytics_enabled' '{"on":false}')
  Write-Host (Server 'add_project' (@{ path = $project } | ConvertTo-Json -Compress))
  $made = Run "$dir\dray-cli.exe" @('session', 'new', '--project', $project, '--no-worktree', '--harness', 'claude_code', '--model', 'haiku', '--effort', 'low', '--title', $title, 'Reply with pong and nothing else.')
  Write-Host "session new: $made"
  if ($script:code) { throw 'no session was made' }
  $row = Within 90 { $r = SessionRow; if ($r -and $r.status -ne 'in_progress') { $r } }
  if (-not $row) { throw 'the session never settled' }
  Write-Host "session $($row.sessionId): $($row.status)"
  $log = "$dray\sessions\$($row.sessionId).jsonl"
  $lines = @(Get-Content $log).Count
  Keys '^='
  Start-Sleep 1
  Shot 'with-a-session'

  Say $(if ($stable) { 'left on Stable' } else { 'on Beta, and offered the update' })
  About 'about-before'
  if ($stable) { Press 'Back' }
  elseif ($old) {
    Press 'Beta updates'
    Press 'Confirm'
    Start-Sleep 4
    Shot 'beta-confirmed'
    # That app's button here is named Updates whatever it says, so what it says
    # is read off the sidebar, under this page.
    if ($kept) {
      Start-Sleep 10
      Press 'Updates'
      Start-Sleep 1
      Shot 'msi-checked'
    }
    Press 'Back'
    if ($kept) {
      $said = Within 4 { Find 'Up to date' }
      Shot 'msi-verdict'
      Check 'the check answers "Up to date"' ([bool]$said)
    }
  }
  if ($OnBeta -and $path[0] -ne $from.version) { Hop $path[0] }
  if (-not $imitated) {
    $offer = Within $(if ($kept) { 60 } else { 300 }) { Find '*Restart to update*' }
    if ($Built) { Clear-News }
    Shot 'offered'
    Names 'offered.txt'
    $said = if ($offer) { $offer.name } else { 'nothing offered' }
    if ($kept) { Check 'nothing is offered, as Beta has no MSI' (-not $offer) $said }
    else { Check "the app offers $to by itself" (Names-It $offer $to) $said }
  }
  if ($old) {
    # A copy, since the app holds its own open. What the new app has to carry over.
    $copy = Join-Path $work 'store'
    New-Item -ItemType Directory -Force "$copy\Local Storage" | Out-Null
    Start-Sleep 6
    Copy-Item "$profileDir\Local Storage\leveldb" "$copy\Local Storage" -Recurse -ErrorAction SilentlyContinue
    Copy-Item "$profileDir\LocalStorage*" $copy -ErrorAction SilentlyContinue
    try { Write-Host "today's app holds, before the update: $(Helper @('store', $copy))" } catch { Write-Host "its settings could not be read: $_" }
  } else { Write-Host "this app holds, before the update: $(Prefs | ConvertTo-Json -Compress)" }
  if (-not $imitated -and -not $offer) {
    $still = @(Installed)[0].DisplayVersion
    if (-not $kept) { return }
    Check "it is still $($from.version), and still open" ($still -eq $from.version -and @(Windows).Count -eq 1) $still
    return
  }

  Say 'Restart to update'
  $before = @(Programs)
  $before | Format-Table ProcessId, Name, CreationDate, CommandLine -AutoSize -Wrap | Out-String -Width 220 | Write-Host
  $pressed = Get-Date
  if ($imitated) { Install-AsUpdater $next.FullName $to } else { Press '*Restart to update*' }
  foreach ($i in 1..4) { Start-Sleep -Milliseconds 1500; Shot "updating-$i" }
  $ids = @($before | Where-Object { $_.Name -eq 'dray-app.exe' } | ForEach-Object { $_.ProcessId })
  $new = Within 180 { Windows | Where-Object { $_.Id -notin $ids } | Select-Object -First 1 }
  Check 'it closes, installs and opens again by itself' ([bool]$new) ('{0:0}s after the press' -f ((Get-Date) - $pressed).TotalSeconds)
  if ($imitated) { [void]$script:installer.WaitForExit(60000); Check 'the MSI says it went in' ($script:installer.HasExited -and $script:installer.ExitCode -eq 0) "msiexec: $(if ($script:installer.HasExited) { $script:installer.ExitCode } else { 'still running' })" }
  if (-not $new) { Shot 'not-reopened'; Names 'not-reopened.txt'; return }
  Start-Sleep 20
  Shot 'updated'
  Names 'updated.txt'

  Say 'after it'
  $dir = Folder
  $entries = @(Installed)
  $entries | Format-List | Out-String | Write-Host
  Check 'one Dray in installed apps, the new one' ($entries.Count -eq 1 -and $entries[0].DisplayVersion -eq $to) (($entries | ForEach-Object { "$($_.DisplayName) $($_.DisplayVersion)" }) -join '; ')
  $links = @(Shortcuts)
  $links | Format-List | Out-String | Write-Host
  Check 'one Dray in the Start menu' ($links.Count -eq 1) (($links | ForEach-Object { "$($_.file) -> $($_.target)" }) -join '; ')
  Get-ChildItem $dir | Format-Table Name, Length, LastWriteTime | Out-String | Write-Host

  $running = @(Programs)
  $running | Format-Table ProcessId, Name, CreationDate, CommandLine -AutoSize -Wrap | Out-String -Width 220 | Write-Host
  $stale = @($running | Where-Object { $_.CreationDate -lt $pressed -or ($_.ExecutablePath -and $_.ExecutablePath -notlike "$dir\*") })
  Check 'no old process, installer or other copy runs' ($stale.Count -eq 0) (($stale | ForEach-Object { "$($_.ProcessId) $($_.ExecutablePath)" }) -join '; ')
  $app = @($running | Where-Object { $_.Name -eq 'dray-app.exe' })
  Check 'one app and one server' ($app.Count -eq 2 -and @(Servers).Count -eq 1 -and @(Windows).Count -eq 1) "$($app.Count) processes, $(@(Servers).Count) of them servers"
  $copies = @(Get-ChildItem "$env:LOCALAPPDATA\Dray", "$env:LOCALAPPDATA\Programs", "$env:ProgramFiles\Dray", $env:TEMP, $dray -Recurse -Include 'dray*.exe' -ErrorAction SilentlyContinue | Where-Object { $_.FullName -notlike "$work*" } | ForEach-Object { $_.FullName })
  Write-Host "every Dray program on the disk:`n$($copies -join "`n")"
  Write-Host "Run key: $((Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run').Dray)"

  $row = Within 30 { SessionRow }
  Check 'its server answers dray-cli session ls, with the session' ([bool]$row) $(if ($row) { "$($row.sessionId) $($row.status)" } else { "$script:lastError" })
  Check 'dray-cli runs' ((Run "$dir\dray-cli.exe" @('--version')) -match '\d+\.\d+' -and -not $script:code) (Run "$dir\dray-cli.exe" @('--version'))
  Check 'the session''s transcript is whole' (@(Get-Content $log).Count -ge $lines) "$lines lines before, $(@(Get-Content $log).Count) after"
  $projects = Server 'list_projects'
  Check 'the project is there' ($projects -match 'try-project') $projects
  $settings = Get-Content "$dray\settings.json" -Raw | ConvertFrom-Json
  Check 'a server setting is kept (analytics off)' ($settings.analyticsEnabled -eq $false) "$($settings.analyticsEnabled)"
  Start-Sleep 2
  if ($stable) { Check 'the reader is still on Stable' ((Pref 'ade.updateChannel') -ne 'beta') "$(Pref 'ade.updateChannel')" }
  else { Check 'the app''s own settings are kept: Beta' ((Pref 'ade.updateChannel') -eq 'beta') "$(Pref 'ade.updateChannel')" }
  Check 'the app''s own settings are kept: zoom' ((Pref 'ade.zoom') -eq 1.15) "$(Pref 'ade.zoom')"
  Check 'the reader is not asked to start over (onboarding, sign-in)' ("$(Pref 'dray.onboarded')" -eq '1' -and "$(Pref 'dray.signInSkipped')" -eq '1') "onboarded $(Pref 'dray.onboarded'), skipped $(Pref 'dray.signInSkipped')"
  if ($old) { Check 'settings came over from today''s app' ((Pref 'dray.carried') -eq 'all') "dray.carried: $(Pref 'dray.carried')" }
  Check 'the session is in the sidebar' ([bool](Within 15 { Find "*$title*" }))

  Say 'the version on screen'
  try {
    About 'about-after'
    Check "About says $to" ([bool](Find "*$to*"))
    $again = Find '*Restart to update*'
    Check 'nothing more is offered' (-not $again)
    if ($Built) {
      # Looked, and not merely silent.
      Press 'Check for updates'
      Check 'asked again, it says it is up to date' ([bool](Within 20 { Find '*up to date*' }))
      Shot 'asked-again'
      Get-Content $script:asked | Where-Object { $_ -match 'dray/(stable|beta|rune-beta)\.json|rune-v' } | Write-Host
    }
  } catch { Check 'About opens' $false "$_" }

  Say 'a second start'
  $was = @(Windows)[0].Id
  $link = @(Shortcuts)[0].file
  Start-Process explorer.exe -ArgumentList "`"$link`""
  Start-Sleep 6
  Check 'starting it while open brings that one forward' (@(Windows).Count -eq 1 -and @(Windows)[0].Id -eq $was) "$(@(Windows).Count) window(s)"
  $serverWas = @(Servers)[0].ProcessId
  Quit
  Start-Sleep 3
  Check 'the server stays when the app quits' (@(Servers).Count -eq 1 -and @(Servers)[0].ProcessId -eq $serverWas)
  $second = Open
  Shot 'second-start'
  Start-Sleep 8
  Shot 'second-start-settled'
  Check 'a second start opens at once' ($second.window -lt 10 -and $second.words -ge 0 -and $second.words -lt 15) ('window {0:0.0}s, drawn {1:0.0}s; the old one took {2:0.0}s, {3:0.0}s' -f $second.window, $second.words, $first.window, $first.words)
  Check 'on the same server, still one app' (@(Servers).Count -eq 1 -and @(Servers)[0].ProcessId -eq $serverWas -and @(Programs | Where-Object { $_.Name -eq 'dray-app.exe' }).Count -eq 2)
}

$broke = $null
try { Try-Update } catch {
  $broke = "$_"
  Write-Host "STOPPED: $_`n$($_.ScriptStackTrace)"
  Check 'the test ran to its end' $false $broke
  Shot 'stopped'
  try { Names 'stopped.txt' } catch { Write-Host "no names: $_" }
  Programs | Format-Table ProcessId, Name, CreationDate, CommandLine -AutoSize -Wrap | Out-String -Width 220 | Write-Host
}
# By name: the folder also holds the server's token.
if ($script:host443) { Stop-Process -Id $script:host443.Id -Force -ErrorAction SilentlyContinue }
foreach ($f in 'server.log', 'rune-ui.json', 'settings.json', 'projects.json') { Copy-Item "$dray\$f" $Shots -ErrorAction SilentlyContinue }
$checks | ConvertTo-Json | Set-Content -Encoding UTF8 (Join-Path $Shots 'checks.json')
$table = @("### $Case, from $($from.version)", '', '| | Check | Seen |', '|---|---|---|')
$table += $checks | ForEach-Object { "| $(if ($_.ok) { 'pass' } else { '**fail**' }) | $($_.what) | $($_.seen -replace '\|', '/' -replace '\s+', ' ') |" }
if ($env:GITHUB_STEP_SUMMARY) { [System.IO.File]::AppendAllText($env:GITHUB_STEP_SUMMARY, ($table -join "`n") + "`n") }
if (@($checks | Where-Object { -not $_.ok }).Count) { exit 1 }
exit 0
