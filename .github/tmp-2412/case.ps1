# Runs every onboarding install through the app's own code under one condition.
param([string]$Case, [string]$Exe, [string]$Only = '')
$ErrorActionPreference = 'Continue'
if ($Case -eq 'exp') { & "$PSScriptRoot\exp.ps1"; exit 0 }
$env:DRAY_2412_INNER = '1'
Remove-Item Env:DRAY_LIVE_NO_WINGET -ErrorAction SilentlyContinue
$root = 'C:\t'
New-Item -ItemType Directory -Force $root | Out-Null
Copy-Item $Exe "$root\t.exe" -Force
icacls $root /grant 'Everyone:(OI)(CI)F' | Out-Null
$Exe = "$root\t.exe"

Write-Host "== stripping gh, Git, Node"
choco uninstall gh git git.install nodejs nodejs.install -y --no-progress 2>&1 | Select-Object -Last 2
$u = "$env:ProgramFiles\Git\unins000.exe"
if (Test-Path $u) { Start-Process $u -ArgumentList '/VERYSILENT','/NORESTART','/SUPPRESSMSGBOXES' -Wait }
Get-ChildItem 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall' | ForEach-Object { Get-ItemProperty $_.PSPath } |
  Where-Object { $_.DisplayName -match '^(Node\.js|GitHub CLI)' } | ForEach-Object {
    Start-Process msiexec.exe -ArgumentList '/x',$_.PSChildName,'/qn','/norestart' -Wait }
foreach ($d in "$env:ProgramFiles\nodejs","$env:ProgramFiles\GitHub CLI","$env:ProgramFiles\Git","C:\hostedtoolcache\windows\node","C:\npm") { cmd /c "rmdir /s /q `"$d`"" 2>$null }
foreach ($p in "$env:ProgramFiles\nodejs\node.exe","$env:ProgramFiles\GitHub CLI\gh.exe","$env:ProgramFiles\Git\bin\bash.exe","C:\ProgramData\chocolatey\bin\gh.exe") { if (Test-Path $p) { Write-Host "STILL THERE $p" } }

$min = 'C:\Windows\system32;C:\Windows;C:\Windows\System32\Wbem;C:\Windows\System32\WindowsPowerShell\v1.0;C:\Windows\System32\OpenSSH'
[Environment]::SetEnvironmentVariable('Path', $min, 'Machine')
[Environment]::SetEnvironmentVariable('Path', "$env:LOCALAPPDATA\Microsoft\WindowsApps", 'User')
$path = "$min;$env:LOCALAPPDATA\Microsoft\WindowsApps"
# A new Windows leaves scripts Restricted.
powershell -NoProfile -Command "Set-ExecutionPolicy Restricted -Scope LocalMachine -Force; Set-ExecutionPolicy Undefined -Scope CurrentUser -Force" 2>$null
Remove-Item Env:PSExecutionPolicyPreference -ErrorAction SilentlyContinue
powershell -NoProfile -Command "Get-ExecutionPolicy -List | Out-String; `$PSVersionTable.PSVersion.ToString(); [Net.ServicePointManager]::SecurityProtocol; (Get-MpComputerStatus).RealTimeProtectionEnabled"
Write-Host "UAC EnableLUA: $((Get-ItemProperty HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System).EnableLUA)"
Write-Host "winget: $(Get-Command winget -ErrorAction SilentlyContinue | ForEach-Object Source)"

$vendors = 'claude.ai','downloads.claude.ai','chatgpt.com','pi.dev','omp.sh','build.stencil.so','x.ai','antigravity.google','registry.npmjs.org','github.com','api.github.com','release-assets.githubusercontent.com','objects.githubusercontent.com','nodejs.org','cdn.winget.microsoft.com'
$binaries = 'downloads.claude.ai','releases.openai.com','persistent.oaistatic.com','build.stencil.so','storage.googleapis.com','antigravity-cli-auto-updater-974169037036.us-central1.run.app','registry.npmjs.org','github.com','release-assets.githubusercontent.com','objects.githubusercontent.com'
$hosts = "$env:SystemRoot\System32\drivers\etc\hosts"
$kept = Get-Content $hosts -Raw
$block = switch ($Case) { 'winget-broken' { ,'cdn.winget.microsoft.com' } 'blocked' { $vendors } 'blocked-binaries' { $binaries } 'api-blocked' { ,'api.github.com' } default { @() } }
if ($block) { Add-Content $hosts ("`r`n" + (($block | ForEach-Object { "127.0.0.1 $_" }) -join "`r`n")); ipconfig /flushdns | Out-Null }

switch ($Case) {
  'no-winget' {
    Get-ChildItem "$env:LOCALAPPDATA\Microsoft\WindowsApps" -Filter winget.exe -Force -ErrorAction SilentlyContinue | Remove-Item -Force
  }
  'gnu-tar' {
    # Git with its Unix tools on PATH, which Git's installer offers.
    New-Item -ItemType Directory -Force C:\gnu | Out-Null
    Invoke-WebRequest -UseBasicParsing 'https://github.com/git-for-windows/git/releases/download/v2.52.0.windows.1/PortableGit-2.52.0-64-bit.7z.exe' -OutFile C:\gnu\g.exe
    & C:\gnu\g.exe -y -oC:\gnu\git | Out-Null; Start-Sleep 20
    $path = "C:\gnu\git\usr\bin;C:\gnu\git\cmd;$path"
    [Environment]::SetEnvironmentVariable('Path', "C:\gnu\git\usr\bin;C:\gnu\git\cmd;$min", 'Machine')
    $env:Path = $path; Write-Host "tar: $((Get-Command tar).Source)"
    $Only = 'claude_code,codex,grok,opencode,antigravity,omp,pi'
  }
  'old-node' {
    Invoke-WebRequest -UseBasicParsing 'https://nodejs.org/dist/v20.19.0/node-v20.19.0-x64.msi' -OutFile C:\t\n.msi
    Start-Process msiexec.exe -ArgumentList '/i','C:\t\n.msi','/qn','/norestart' -Wait
    $path = "$path;$env:ProgramFiles\nodejs"
    & "$env:ProgramFiles\nodejs\node.exe" --version
    $Only = 'pi'
  }
  'policy' {
    New-Item -Force 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\PowerShell' | Out-Null
    Set-ItemProperty 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\PowerShell' EnableScripts 0 -Type DWord
  }
  'user-msi' {
    # A Windows PC lets a standard user install for themselves; Server doesn't.
    New-Item -Force 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\Installer' | Out-Null
    Set-ItemProperty 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\Installer' DisableMSI 0 -Type DWord
  }
  'locked-down' { [Environment]::SetEnvironmentVariable('__PSLockdownPolicy', '4', 'Machine') }
  'disk-full' {
    $free = (Get-PSDrive C).Free
    fsutil file createnew C:\filler.bin ($free - 60MB) | Out-Null
  }
}

$agents = 'claude_code','codex','grok','opencode','antigravity','omp','pi'
$steps = @('gh','git') + $agents
if ($Case -eq 'api-blocked') { $Only = 'gh,git,pi' }
if ($Only) { $steps = $Only -split ',' }

$run = @'
param([string]$Exe, [string]$Path, [string]$Steps)
$env:Path = $Path
if ((whoami) -like '*\jo smith') {
  $env:USERNAME = 'Jo Smith'; $env:HOMEDRIVE = 'C:'
  $env:USERPROFILE = [Environment]::GetFolderPath('UserProfile'); $env:HOMEPATH = '\Users\Jo Smith'
  $env:LOCALAPPDATA = "$env:USERPROFILE\AppData\Local"; $env:APPDATA = "$env:USERPROFILE\AppData\Roaming"
  $s = (New-Object -ComObject Scripting.FileSystemObject).GetFolder($env:LOCALAPPDATA).ShortPath
  New-Item -ItemType Directory -Force "$env:LOCALAPPDATA\Temp" | Out-Null
  $env:TEMP = "$s\Temp"; $env:TMP = $env:TEMP
  "user $(whoami) profile $env:USERPROFILE temp $env:TEMP admin $(([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole('Administrators'))"
}
Remove-Item Env:PSModulePath -ErrorAction SilentlyContinue
Remove-Item Env:PSExecutionPolicyPreference -ErrorAction SilentlyContinue
$env:RUST_BACKTRACE = '0'; $env:DRAY_2412_INNER = '1'
foreach ($s in $Steps -split ',') {
  $test = switch ($s) { 'gh' { 'tool_install::tests::live_gh_install_is_found_without_a_restart' } 'git' { 'tool_install::tests::live_git_install_is_found_without_a_restart' } default { 'agent_updates::tests::live_install_is_found_and_runs' } }
  $env:DRAY_LIVE_AGENT = $s
  $t = Get-Date
  $out = cmd /c "`"$Exe`" $test --ignored --exact --nocapture 2>&1"
  $ok = $LASTEXITCODE -eq 0
  "RESULT $s $(if ($ok) { 'ok' } else { 'FAILED' }) $([int]((Get-Date) - $t).TotalSeconds)s"
  $out | Where-Object { $_ -and $_ -notmatch '^(running|test |failures:|successes|note: run)' } | Select-Object -Last 14 | ForEach-Object { "    $_" }
}
'@
Set-Content "$root\run.ps1" $run -Encoding UTF8

if ($Case -eq 'fresh') {
  $env:Path = $path
  & $Exe agent_updates::tests install_error tool_install::tests download::tests 2>&1 | Select-Object -Last 45 | ForEach-Object { "UNIT $_" }
}
if ($Case -like 'user*') {
  $pw = ConvertTo-SecureString 'Dr4y!Onboard-2412' -AsPlainText -Force
  New-LocalUser 'Jo Smith' -Password $pw -PasswordNeverExpires | Out-Null
  Add-LocalGroupMember Users 'Jo Smith' -ErrorAction SilentlyContinue
  $cred = New-Object PSCredential("$env:COMPUTERNAME\Jo Smith", $pw)
  $p = Start-Process "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe" -Credential $cred -LoadUserProfile -WorkingDirectory $root -PassThru `
    -ArgumentList "-NoProfile -ExecutionPolicy Bypass -Command `"& ([scriptblock]::Create((Get-Content -Raw $root\run.ps1))) $Exe '$min;C:\Users\Jo Smith\AppData\Local\Microsoft\WindowsApps' '$($steps -join ',')' *> $root\out.txt`""
  $p.WaitForExit(50 * 60000) | Out-Null
  Write-Host "exit $($p.ExitCode)"
  Get-Content "$root\out.txt"
} else {
  & ([scriptblock]::Create($run)) $Exe $path ($steps -join ',')
}
Remove-Item C:\filler.bin -ErrorAction SilentlyContinue
[Environment]::SetEnvironmentVariable('__PSLockdownPolicy', $null, 'Machine')
Set-Content $hosts $kept
exit 0
