<#
 T-007: замер задержки открытия панели, CPU и памяти в простое (NFR-01, NFR-03, NFR-04).
 Запуск:  powershell -File tools/measure.ps1 [-Exe path\to\aeroswitch.exe] [-IdleSeconds 20] [-Opens 30]
 Хоткей для замеров — Ctrl+Alt+Shift+F11 (не конфликтует с дефолтным). Заголовки окон не логируются.
 Результат — «на этой машине»; эталонное железо ТЗ (раздел 16) ещё не зафиксировано.
#>
param(
  [string]$Exe = "target\release\aeroswitch.exe",
  [int]$IdleSeconds = 20,
  [int]$Opens = 30
)
Add-Type -Namespace W -Name K -MemberDefinition '[DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);'
function Press([byte]$vk) { [W.K]::keybd_event($vk,0,0,[UIntPtr]::Zero); [W.K]::keybd_event($vk,0,2,[UIntPtr]::Zero) }
function Hold([byte]$vk,[bool]$up) { [W.K]::keybd_event($vk,0,$(if($up){2}else{0}),[UIntPtr]::Zero) }

$log = [IO.Path]::GetTempFileName()
$env:AEROSWITCH_HOTKEY = "ctrl+alt+shift+f11"
$env:AEROSWITCH_TRACE = "1"
$p = Start-Process -FilePath $Exe -PassThru -RedirectStandardError $log -WindowStyle Hidden
try {
  Start-Sleep -Seconds 4   # старт процесса не входит в NFR-01 («без холодного запуска»)
  $p.Refresh(); $cpu0 = $p.TotalProcessorTime.TotalSeconds
  Start-Sleep -Seconds $IdleSeconds
  $p.Refresh(); $cpu1 = $p.TotalProcessorTime.TotalSeconds
  $idleCpuPct = ($cpu1 - $cpu0) / $IdleSeconds / [Environment]::ProcessorCount * 100   # доля всех логических ядер
  $idleCpuCore = ($cpu1 - $cpu0) / $IdleSeconds * 100                                  # доля одного ядра
  $wsMb = [math]::Round($p.WorkingSet64 / 1MB, 1)
  $privMb = [math]::Round($p.PrivateMemorySize64 / 1MB, 1)

  for ($i = 0; $i -lt $Opens; $i++) {
    Hold 0x11 $false; Hold 0x12 $false; Hold 0x10 $false; Press 0x7A; Hold 0x10 $true; Hold 0x12 $true; Hold 0x11 $true
    Start-Sleep -Milliseconds 600
    Press 0x1B            # Escape
    Start-Sleep -Milliseconds 400
  }
  Start-Sleep -Milliseconds 500
  $lat = Get-Content $log | ForEach-Object { if ($_ -match 'open_latency_ms=([\d.]+)') { [double]$Matches[1] } } | Sort-Object
  "Idle ($IdleSeconds s): CPU = {0:N2}% одного ядра, WorkingSet = {1} MB, Private = {2} MB" -f $idleCpuCore, $wsMb, $privMb
  if ($lat.Count -gt 0) {
    $p50 = $lat[[int][math]::Floor(($lat.Count - 1) * 0.50)]
    $p95 = $lat[[int][math]::Ceiling(($lat.Count - 1) * 0.95)]
    "Open latency (n={0}): p50 = {1} ms, p95 = {2} ms, max = {3} ms" -f $lat.Count, $p50, $p95, $lat[-1]
  } else { "Open latency: нет данных (хоткей не сработал?)" }
} finally {
  Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
  Remove-Item $log -ErrorAction SilentlyContinue
}
