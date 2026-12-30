# Instala o actualiza IDKChat para tu usuario de Windows, sin administrador.
#
#   irm https://raw.githubusercontent.com/prolukyj-maker/IDKChat/main/instalar.ps1 | iex
#
# Se quita desde Configuración > Aplicaciones. Tus datos se conservan.

# Todo va en una función: con «iex», un «exit» cerraría la terminal, y así
# tampoco quedan variables sueltas en ella.
function Instalar-IDKChat {
    $ErrorActionPreference = 'Stop'
    # Con la barra de progreso, PowerShell 5 baja decenas de veces más lento.
    $ProgressPreference = 'SilentlyContinue'
    $origen = if ($env:IDKCHAT_ORIGEN) { $env:IDKCHAT_ORIGEN } else { 'https://github.com/prolukyj-maker/IDKChat/releases/latest/download' }
    $archivo = 'idkchat-windows-x86_64.exe'
    $carpeta = Join-Path $env:LOCALAPPDATA 'Programs\idkchat-rs'
    $programa = Join-Path $carpeta 'IDKChat.exe'
    $nuevo = Join-Path $carpeta 'IDKChat.nuevo.exe'
    try {
        if (-not [Environment]::Is64BitOperatingSystem) { throw 'Hace falta Windows de 64 bits.' }
        [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
        New-Item -ItemType Directory -Force -Path $carpeta | Out-Null

        Write-Host 'Bajando IDKChat...'
        Invoke-WebRequest -UseBasicParsing -Uri "$origen/$archivo" -OutFile $nuevo
        $sumas = Join-Path $carpeta 'SHA256SUMS'
        Invoke-WebRequest -UseBasicParsing -Uri "$origen/SHA256SUMS" -OutFile $sumas
        $linea = Get-Content $sumas | Where-Object { $_.EndsWith("  $archivo") } | Select-Object -First 1
        Remove-Item $sumas
        if (-not $linea -or (Get-FileHash $nuevo -Algorithm SHA256).Hash -ne $linea.Split(' ')[0]) {
            throw 'La descarga llegó dañada: no se instaló nada.'
        }

        # Al cerrar la ventana sigue en la bandeja: se le pide que salga, y al
        # terminar se vuelve a abrir.
        $abierto = @(Get-Process -Name IDKChat -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $programa })
        if ($abierto) {
            # Para dejarlo como estaba: con ventana o solo en la bandeja.
            $conVentana = @($abierto | Where-Object { $_.MainWindowHandle -ne 0 }).Count -gt 0
            Write-Host 'Cerrando el que está abierto...'
            Start-Process $nuevo -ArgumentList '--salir' -Wait
            $abierto | Wait-Process -Timeout 20 -ErrorAction SilentlyContinue
            if ($abierto | Where-Object { -not $_.HasExited }) { throw 'IDKChat sigue abierto. Elige Salir en su icono, junto al reloj, y vuelve a pegar el comando.' }
        }
        Move-Item -Force $nuevo $programa

        # El acceso del menú Inicio. Si estaba el de la versión vieja, queda este.
        $acceso = Join-Path ([Environment]::GetFolderPath('Programs')) 'IDKChat.lnk'
        $enlace = (New-Object -ComObject WScript.Shell).CreateShortcut($acceso)
        $enlace.TargetPath = $programa
        $enlace.WorkingDirectory = $carpeta
        $enlace.Description = 'WhatsApp de escritorio'
        $enlace.Save()

        # Los enlaces de WhatsApp se abren aquí. Solo la primera vez: después
        # manda lo que se elija en el menú.
        if (-not (Test-Path 'HKCU:\Software\IDKChat')) { Start-Process $programa -ArgumentList '--enlaces', 'si' -Wait }

        # Para quitarlo desde Configuración. Sin tildes: PowerShell 5 lee mal
        # los archivos UTF-8 sin marca.
        $quitar = Join-Path $carpeta 'quitar.ps1'
        $clave = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\idkchat-rs'
        @'
$carpeta = $PSScriptRoot
$programa = Join-Path $carpeta 'IDKChat.exe'
Get-Process -Name IDKChat -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $programa } | Stop-Process -Force -PassThru | Wait-Process
Start-Process $programa -ArgumentList '--enlaces', 'quita' -Wait
$acceso = Join-Path ([Environment]::GetFolderPath('Programs')) 'IDKChat.lnk'
if ((Test-Path $acceso) -and (New-Object -ComObject WScript.Shell).CreateShortcut($acceso).TargetPath -eq $programa) { Remove-Item $acceso }
Remove-Item -Recurse -Force 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\idkchat-rs' -ErrorAction SilentlyContinue
Remove-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name IDKChat -ErrorAction SilentlyContinue
Remove-Item -Recurse -Force 'HKCU:\Software\Classes\AppUserModelId\IDKChat.Escritorio' -ErrorAction SilentlyContinue
Remove-Item -Force $programa, $PSCommandPath
if (-not (Get-ChildItem -Force $carpeta)) { Set-Location $env:TEMP; Remove-Item $carpeta }
'@ | Set-Content -Encoding Ascii $quitar
        New-Item -Force -Path $clave | Out-Null
        $datos = @{
            DisplayName     = 'IDKChat'
            DisplayIcon     = $programa
            DisplayVersion  = (Get-Item $programa).VersionInfo.ProductVersion
            Publisher       = 'IDKChat'
            InstallLocation = $carpeta
            UninstallString = "powershell.exe -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File `"$quitar`""
        }
        foreach ($d in $datos.GetEnumerator()) { New-ItemProperty -Force -Path $clave -Name $d.Key -Value ([string]$d.Value) | Out-Null }
        foreach ($n in 'NoModify', 'NoRepair') { New-ItemProperty -Force -Path $clave -Name $n -Value 1 -PropertyType DWord | Out-Null }

        # FFmpeg es lo que deja oír audios y ver videos. Si falla, el chat igual sirve.
        # Lo instalado hace un rato no se ve en una terminal que ya estaba abierta.
        $env:Path += ';' + [Environment]::GetEnvironmentVariable('Path', 'User')
        if (-not (Get-Command ffmpeg -ErrorAction SilentlyContinue)) {
            if (Get-Command winget -ErrorAction SilentlyContinue) {
                Write-Host 'Instalando FFmpeg, para los audios y los videos...'
                winget install --id Gyan.FFmpeg --exact --source winget --scope user --silent --accept-package-agreements --accept-source-agreements | Out-Host
                if ($LASTEXITCODE -ne 0) { Write-Warning 'No se pudo instalar FFmpeg. Sin él no se oyen audios ni se ven videos: winget install Gyan.FFmpeg' }
            }
            else { Write-Warning 'Para oír audios y ver videos instala FFmpeg: https://ffmpeg.org/download.html' }
        }
        $env:Path += ';' + [Environment]::GetEnvironmentVariable('Path', 'User')
        if ($abierto) {
            if ($conVentana) { Start-Process $programa } else { Start-Process $programa -ArgumentList '--oculto' }
            Write-Host 'Listo. IDKChat quedó actualizado y abierto otra vez.'
        }
        else { Write-Host 'Listo. Abre IDKChat desde el menú Inicio.' }
    }
    catch {
        Remove-Item -Force $nuevo -ErrorAction SilentlyContinue
        Write-Host "No se pudo instalar IDKChat: $($_.Exception.Message)" -ForegroundColor Red
        # En las pruebas automáticas hay que enterarse.
        if ($env:CI) { throw }
    }
}
Instalar-IDKChat
