# Run with Windows PowerShell 5.1 and the executable printed by
# cargo test --features desktop-tests --lib --no-run (in src-tauri).
# Only plays generated silence. Never changes the system volume or another player.
param([Parameter(Mandatory = $true)][string]$TestBinary)

$ErrorActionPreference = "Stop"
$binary = (Resolve-Path -LiteralPath $TestBinary).Path
$folder = [System.IO.Directory]::CreateDirectory(
    [System.IO.Path]::Combine([System.IO.Path]::GetTempPath(), "sysora-media-" + [guid]::NewGuid()))
$wav = Join-Path $folder.FullName "silent.wav"
$stdout = Join-Path $folder.FullName "result.txt"
$stderr = Join-Path $folder.FullName "error.txt"
$existing = $env:SYSORA_TEST_PLAYER
try {
    # Eight seconds of stereo 16-bit PCM at 48 kHz.
    $length = 8 * 48000 * 4
    $writer = [System.IO.BinaryWriter]::new([System.IO.File]::Create($wav))
    try {
        $writer.Write([Text.Encoding]::ASCII.GetBytes("RIFF"))
        $writer.Write([int]($length + 36))
        $writer.Write([Text.Encoding]::ASCII.GetBytes("WAVEfmt "))
        $writer.Write([int]16)
        $writer.Write([int16]1)
        $writer.Write([int16]2)
        $writer.Write([int]48000)
        $writer.Write([int]192000)
        $writer.Write([int16]4)
        $writer.Write([int16]16)
        $writer.Write([Text.Encoding]::ASCII.GetBytes("data"))
        $writer.Write([int]$length)
        $writer.Write([byte[]]::new($length))
    } finally {
        $writer.Dispose()
    }

    $player = [Windows.Media.Playback.MediaPlayer,Windows.Media.Playback,ContentType=WindowsRuntime]::new()
    $source = [Windows.Media.Core.MediaSource,Windows.Media.Core,ContentType=WindowsRuntime]::CreateFromUri([uri]$wav)
    $player.Volume = 0
    $player.Source = $source
    $player.Play()
    Start-Sleep -Milliseconds 850
    if ($player.PlaybackSession.PlaybackState -ne "Playing") { throw "No active test session" }
    $env:SYSORA_TEST_PLAYER = "powershell.exe"
    $runner = Start-Process -FilePath $binary -WindowStyle Hidden -PassThru -RedirectStandardOutput $stdout -RedirectStandardError $stderr -ArgumentList @(
        "--ignored", "--nocapture", "island_media_read_probe", "media_subscribe_probe", "process_loopback_probe", "active_player_probe")
    $null = $runner.Handle
    Start-Sleep -Seconds 2
    $player.Pause()
    $runner.WaitForExit()
    $result = Get-Content -LiteralPath $stdout -Raw
    Write-Output $result
    Get-Content -LiteralPath $stderr
    if ($runner.ExitCode -ne 0 -or $result -notmatch "4 passed") { throw "Media probes failed" }
} finally {
    $env:SYSORA_TEST_PLAYER = $existing
    if ($player) { $player.Dispose() }
    if ($source) { $source.Dispose() }
    foreach ($file in @($stdout, $stderr, $wav)) {
        if (Test-Path -LiteralPath $file) { Remove-Item -LiteralPath $file }
    }
    [System.IO.Directory]::Delete($folder.FullName)
}
