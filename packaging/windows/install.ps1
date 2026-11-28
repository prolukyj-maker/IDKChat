$ErrorActionPreference = 'Stop'
$updating = [bool]$env:IDKCHAT_UPDATE_PID
if ($updating) {
    $running = Get-Process -Id ([int]$env:IDKCHAT_UPDATE_PID) -ErrorAction SilentlyContinue
    if ($running -and !$running.WaitForExit(60000)) { throw 'IDKChat sigue abierto.' }
}
Remove-Item Env:IDKCHAT_UPDATE_PID -ErrorAction SilentlyContinue
$meta = Get-Content runtime.json -Raw | ConvertFrom-Json
$parent = Join-Path $env:LOCALAPPDATA 'Programs'
$target = Join-Path $parent 'IDKChat'
$stage = Join-Path $parent ('IDKChat-stage-' + [guid]::NewGuid())
$backup = "$stage.old"
New-Item -ItemType Directory -Path $stage -Force | Out-Null
try {
    Write-Host 'Descargando Electron...'
    [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
    Invoke-WebRequest -UseBasicParsing -Uri $meta.url -OutFile runtime.zip
    if ((Get-FileHash runtime.zip -Algorithm SHA256).Hash -ne $meta.sha256) { throw 'Descarga de Electron incorrecta.' }
    Expand-Archive runtime.zip $stage
    Expand-Archive payload.zip $stage -Force
    Remove-Item (Join-Path $stage 'resources/default_app.asar')
    Rename-Item (Join-Path $stage 'electron.exe') 'IDKChat.exe'
    if (Test-Path $target) {
        if (!(Test-Path (Join-Path $target 'resources/backend/idkchat-server.exe'))) { throw "La carpeta $target ya existe." }
        Move-Item $target $backup
    }
    try { Move-Item $stage $target }
    catch { if (Test-Path $backup) { Move-Item $backup $target }; throw }
    $shell = New-Object -ComObject WScript.Shell
    $link = $shell.CreateShortcut((Join-Path ([Environment]::GetFolderPath('Programs')) 'IDKChat.lnk'))
    $link.TargetPath = Join-Path $target 'IDKChat.exe'
    $link.WorkingDirectory = $target
    $link.Save()
    if ($updating) {
        try { Start-Process -FilePath $link.TargetPath }
        catch {
            if (Test-Path $backup) { Move-Item $target $stage; Move-Item $backup $target }
            throw
        }
    }
    if (Test-Path $backup) { Remove-Item $backup -Recurse -Force }
} catch {
    if ($updating -and (Test-Path (Join-Path $target 'IDKChat.exe'))) {
        Start-Process -FilePath (Join-Path $target 'IDKChat.exe')
        (New-Object -ComObject WScript.Shell).Popup("La actualización falló: $_", 0, 'IDKChat', 16) | Out-Null
    }
    throw
} finally {
    if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
}
