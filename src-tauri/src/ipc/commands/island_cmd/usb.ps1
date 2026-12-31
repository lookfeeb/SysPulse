$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
$devices = @(foreach ($disk in Get-Disk | Where-Object { $_.BusType -eq 'USB' -and !$_.IsSystem -and !$_.IsBoot -and !$_.IsOffline }) {
    $physical = Get-CimInstance -ClassName Win32_DiskDrive -Filter "Index=$($disk.Number)"
    if (!$physical.PNPDeviceID) { continue }
    $volumes = @(foreach ($partition in Get-Partition -DiskNumber $disk.Number) {
        if ($partition.DriveLetter -notmatch '^[A-Z]$') { continue }
        $volume = Get-Volume -DriveLetter $partition.DriveLetter -ErrorAction SilentlyContinue
        @{ letter = [string]$partition.DriveLetter; size = $volume.Size; free = $volume.SizeRemaining }
    })
    if ($volumes.Count) {
        @{ instance = $physical.PNPDeviceID; name = $disk.FriendlyName; volumes = $volumes }
    }
})
ConvertTo-Json -InputObject $devices -Depth 5 -Compress
