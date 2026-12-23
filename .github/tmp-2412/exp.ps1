# How a wrapped install script's failure can be read back.
$dir = 'C:\t'; New-Item -ItemType Directory -Force $dir | Out-Null
$wrap = @'
try{[Net.ServicePointManager]::SecurityProtocol=[Net.ServicePointManager]::SecurityProtocol -bor 3072}catch{};
try{[Console]::OutputEncoding=New-Object Text.UTF8Encoding $false}catch{};
$ProgressPreference='SilentlyContinue';$Error.Clear();
try{Invoke-Expression (Get-Content -Raw -Encoding UTF8 -LiteralPath $env:DRAY_INSTALL_SCRIPT)}catch{$drayCaught=$_;throw}finally{
@("mode`t$($ExecutionContext.SessionState.LanguageMode)")+@(@($drayCaught)+@($Error)|Where-Object{$_}|Select-Object -First 20|ForEach-Object{$e=$_.Exception;"$($_.FullyQualifiedErrorId)`t$($_.CategoryInfo.Reason)`t$($e.Status)`t$($e.HResult)`t$($e.InnerException.HResult)`t$($e.InnerException.InnerException.HResult)`t$($e.InnerException.Status)`t$($e.Response.StatusCode.value__)`t$(($e.Message -replace '\s+',' '))"})|Set-Content -Encoding UTF8 -LiteralPath $env:DRAY_INSTALL_REPORT}
'@
$scripts = [ordered]@{
  dns = '$ErrorActionPreference="Stop"; irm https://no-such-host.invalid/x'
  refused = '$ErrorActionPreference="Stop"; irm https://127.0.0.1:9/x'
  http404 = '$ErrorActionPreference="Stop"; irm https://github.com/monorepo-labs/dray/nope'
  tls = '$ErrorActionPreference="Stop"; irm https://self-signed.badssl.com/'
  claude = '$ErrorActionPreference="Stop"; try { irm https://no-such-host.invalid/x -ErrorAction Stop } catch { Write-Error "Failed to get latest version: $_"; exit 1 }'
  method = '$ErrorActionPreference="Stop"; $r=[Net.HttpWebRequest]::Create("https://no-such-host.invalid/x"); $r.GetResponse()'
  exit3 = 'Write-Host "bad thing"; exit 3'
  throw = 'throw "Fatal: went wrong"'
  native = 'cmd /c "echo oops 1>&2 & exit 5"; if($LASTEXITCODE){Write-Error "native failed"; exit $LASTEXITCODE}'
  okhandled = 'try { Get-Command nope -ErrorAction Stop } catch {}; Write-Host "h$([char]0xe9)llo"; "done"'
  missing = 'nosuchcommand --x'
  denied = '$ErrorActionPreference="Stop"; New-Item -ItemType File "C:\System Volume Information\x" | Out-Null'
  full = '$ErrorActionPreference="Stop"; $f=[IO.File]::Create("C:\t\big"); try { $f.SetLength(9000GB) } finally { $f.Close(); del C:\t\big }'
  iwr = '$ErrorActionPreference="Stop"; Invoke-WebRequest https://pi.dev/install.ps1 -OutFile C:\t\x.txt; "len $((gi C:\t\x.txt).Length)"; (Invoke-WebRequest https://pi.dev/install.ps1).Content.Length'
  stdin = '$a = Read-Host "Go? [Y/n]"; "answer [$a]"'
  path = '"$($MyInvocation.MyCommand.Path)|$PSScriptRoot|$([Console]::IsInputRedirected)|$([Console]::IsOutputRedirected)"'
  amsi = '"AMSI Test Sample: 7e72c3ce-861b-4339-8740-0ac1484c1386"'
}
function Go($name, $text, $command) {
  Set-Content "$dir\s.ps1" $text -Encoding UTF8 -NoNewline
  Remove-Item "$dir\r.txt" -ErrorAction SilentlyContinue
  $i = New-Object Diagnostics.ProcessStartInfo 'powershell'
  foreach ($a in '-NoProfile','-ExecutionPolicy','Bypass','-Command',$command) { $i.ArgumentList.Add($a) }
  $i.RedirectStandardInput = $i.RedirectStandardOutput = $i.RedirectStandardError = $true
  $i.StandardOutputEncoding = [Text.Encoding]::UTF8
  $i.CreateNoWindow = $true; $i.UseShellExecute = $false
  $i.Environment.Remove('PSModulePath') | Out-Null
  $i.Environment['DRAY_INSTALL_SCRIPT'] = "$dir\s.ps1"; $i.Environment['DRAY_INSTALL_REPORT'] = "$dir\r.txt"
  $p = [Diagnostics.Process]::Start($i); $p.StandardInput.Close()
  $o = $p.StandardOutput.ReadToEndAsync(); $e = $p.StandardError.ReadToEndAsync()
  if (-not $p.WaitForExit(120000)) { $p.Kill($true); "TIMED OUT" }
  "### $name exit=$($p.ExitCode)"
  "out: $($o.Result.Trim())"; "err: $($e.Result.Trim())"
  if (Test-Path "$dir\r.txt") { Get-Content "$dir\r.txt" | ForEach-Object { "  | $_" } } else { "  (no report)" }
}
foreach ($k in $scripts.Keys) { Go $k $scripts[$k] $wrap }
"######## same, as today: script text on the command line"
foreach ($k in 'dns','claude','method','tls') { Go "$k-today" $scripts[$k] $scripts[$k] }
"######## locked down"
[Environment]::SetEnvironmentVariable('__PSLockdownPolicy', '4', 'Machine')
foreach ($k in 'dns','method','okhandled','path') { Go "$k-clm" $scripts[$k] $wrap }
[Environment]::SetEnvironmentVariable('__PSLockdownPolicy', $null, 'Machine')
exit 0
