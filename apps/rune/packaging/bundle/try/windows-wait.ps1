# Does an update go in while the last app is still closing? The setup in
# <folder>\new as it was released, against the same files packed with hooks.nsh
# as it is here. On one of GitHub's runners alone: it installs Dray for real.
# ASCII only: Windows PowerShell 5.1 reads a file with no mark as ANSI.
param([Parameter(Mandatory)][string]$Built, [Parameter(Mandatory)][string]$Shots, [int]$Times = 8, [ValidateSet('released', 'waits')][string]$Only = 'waits')
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
if ($env:RUNNER_ENVIRONMENT -ne 'github-hosted') { throw 'only on a runner of GitHub''s, which is thrown away' }
[Environment]::SetEnvironmentVariable('DRAY_NO_ANALYTICS', '1', 'User'); $env:DRAY_NO_ANALYTICS = '1'
$work = Join-Path $env:RUNNER_TEMP 'wait'; New-Item -ItemType Directory -Force $work, $Shots | Out-Null
$repo = (Resolve-Path "$PSScriptRoot\..\..\..\..\..").Path
$dir = Join-Path $env:LOCALAPPDATA 'Dray'; $exe = Join-Path $dir 'dray-app.exe'
function Native([scriptblock]$do) { $ErrorActionPreference = 'Continue'; & $do 2>&1 | ForEach-Object { "$_" } | Write-Host; if ($LASTEXITCODE) { throw "exit $LASTEXITCODE" } }

$released = (Get-ChildItem "$Built\new" -Recurse -Filter '*-setup.exe' | Select-Object -First 1).FullName
$version = [regex]::Match($released, 'Dray_([^_]+)_x64-setup').Groups[1].Value
Write-Host "== pack $version again, with the wait"
Native { git -C $repo sparse-checkout set apps/rune/packaging apps/desktop/src-tauri/icons apps/desktop/src-tauri/windows }
Native { 7z x -y "-o$work\in" $released }
Push-Location "$repo\apps\rune\packaging\bundle"
$t = 'x86_64-pc-windows-msvc'
New-Item -ItemType Directory -Force "target\$t\release", 'target\beside' | Out-Null
Copy-Item "$work\in\dray-app.exe" "target\$t\release\"
Copy-Item "$work\in\dray-cli.exe" "target\beside\dray-cli-$t.exe"
Copy-Item "$work\in\dray-island.exe" "target\beside\dray-island-$t.exe"
Copy-Item "$work\in\LICENCES.txt" 'target\beside\'
Native { npm.cmd install --prefix $work --no-audit --no-fund '@tauri-apps/cli@2.13.1' }
'{"version":"' + $version + '","bundle":{"createUpdaterArtifacts":false}}' | Set-Content -Encoding ASCII "$work\more.json"
Native { node "$work\node_modules\@tauri-apps\cli\tauri.js" bundle --ci --target $t --bundles nsis --no-binary-patching --config "$work\more.json" }
$waits = (Get-ChildItem "target\$t\release\bundle\nsis" -Filter '*-setup.exe' | Select-Object -First 1).FullName
Pop-Location
$setups = [ordered]@{ $Only = @{ released = $released; waits = $waits }[$Only] }

# A service, which Restart Manager can't close. It lets go by itself.
$cs = @'
using System; using System.IO; using System.ServiceProcess; using System.Threading;
public class Hold : ServiceBase {
  FileStream f;
  public Hold() { ServiceName = "TryHold"; CanStop = false; }
  protected override void OnStart(string[] a) {
    f = new FileStream(a[0], FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
    new Thread(() => { Thread.Sleep(int.Parse(a[1]) * 1000); f.Close(); Stop(); Environment.Exit(0); }).Start();
  }
  public static void Main() { Run(new Hold()); }
}
'@
Add-Type -TypeDefinition $cs -ReferencedAssemblies System.ServiceProcess -OutputAssembly "$work\hold.exe" -OutputType ConsoleApplication
New-Service TryHold -BinaryPathName "$work\hold.exe" | Out-Null

function Dray { @(Get-Process dray-app, dray-island -ErrorAction SilentlyContinue) }
function Ended([scriptblock]$is, [int]$seconds) { $end = (Get-Date).AddSeconds($seconds); while (-not (& $is)) { if ((Get-Date) -gt $end) { return $false }; Start-Sleep -Milliseconds 100 }; $true }
function Why([datetime]$since) {
  @(Get-WinEvent -FilterHashtable @{ LogName = 'Application'; ProviderName = 'Microsoft-Windows-RestartManager'; StartTime = $since } -ErrorAction SilentlyContinue |
    Where-Object { $_.Id -ne 10000 -and $_.Id -ne 10001 } | ForEach-Object { "$($_.Id) $($_.Message -replace '\s+', ' ')" }) -join ' | '
}

Write-Host '== a first install'
$p = Start-Process $released -ArgumentList '/S' -PassThru; if (-not $p.WaitForExit(120000) -or $p.ExitCode) { throw 'the first install' }
$bad = 0
Write-Host '== held for five seconds by something that cannot be closed'
foreach ($name in $setups.Keys) { foreach ($i in @()) {
  (Get-Service TryHold).Start([string[]]@($exe, '5')); [void](Ended { (Get-Service TryHold).Status -eq 'Running' } 10)
  $from = Get-Date
  $p = Start-Process $setups[$name] -ArgumentList '/S', '/UPDATE' -PassThru
  $done = $p.WaitForExit(60000)
  Write-Host ("{0,-9} exit {1} after {2:0.0}s  {3}" -f $name, $(if ($done) { $p.ExitCode } else { 'none' }), ((Get-Date) - $from).TotalSeconds, (Why $from))
  if ($name -eq 'waits' -and (-not $done -or $p.ExitCode)) { $bad++ }
  if ($name -eq 'released' -and $done -and -not $p.ExitCode) { Write-Host 'note: this one was to fail' }
  [void](Ended { (Get-Service TryHold).Status -eq 'Stopped' } 20)
} }

Write-Host "== $Times updates each, of an app that is closing"
$until = (Get-Date).AddMinutes(8)
$fails = @{ released = 0; waits = 0 }; $slow = @{ released = 0.0; waits = 0.0 }
foreach ($i in 1..$Times) { foreach ($name in $setups.Keys) {
  # Open for as long as it takes to press the button, after an install put it there.
  if ((Get-Date) -gt $until) { Write-Host "out of time at #$i"; break }
  if (-not (Dray)) { [void](Start-Process $exe) }
  [void](Ended { @(Dray | Where-Object { $_.MainWindowHandle -ne 0 }).Count -gt 0 } 60)
  Start-Sleep 3
  $app = @(Dray | Where-Object { $_.Name -eq 'dray-app' -and $_.MainWindowHandle -ne 0 })[0]
  # As its updater does: the server, the setup, then itself.
  Dray | Where-Object { $_.Name -eq 'dray-app' -and $_.Id -ne $app.Id } | Stop-Process -Force -ErrorAction SilentlyContinue
  $from = Get-Date
  $p = Start-Process $setups[$name] -ArgumentList '/S', '/UPDATE', '/R' -PassThru
  Start-Sleep -Milliseconds (Get-Random -Maximum 600)
  Dray | Where-Object { $_.Id -eq $app.Id } | Stop-Process -Force -ErrorAction SilentlyContinue
  $done = $p.WaitForExit(90000); $took = ((Get-Date) - $from).TotalSeconds
  if (-not $done -or $p.ExitCode) { $fails[$name]++; Write-Host ("{0,-9} #{1} exit {2} after {3:0.0}s  {4}" -f $name, $i, $(if ($done) { $p.ExitCode } else { 'none' }), $took, (Why $from)) }
  if ($took -gt $slow[$name]) { $slow[$name] = $took }
  [void](Ended { [bool](Dray) } 8)
  Write-Host ("{0} #{1} {2:0.0}s, {3} MB free, by Restart Manager: {4}" -f $name, $i, $took, [int]((Get-CimInstance Win32_OperatingSystem).FreePhysicalMemory / 1024), (Why $from))
} }
foreach ($name in $setups.Keys) { Write-Host ("RESULT {0}: {1} of {2} failed, the slowest took {3:0.0}s" -f $name, $fails[$name], $Times, $slow[$name]) }
if ($fails.waits + $bad) { exit 1 }
exit 0
