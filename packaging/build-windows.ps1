# Arma EVA01 para Windows en target\EVA01-App y, con -Install, lo instala
# en %LOCALAPPDATA%\Programs\EVA01 con su acceso en el menú Inicio.
[CmdletBinding()]
param(
    [switch]$InstallVoice,
    [switch]$InstallModel,
    [ValidateSet('canary-180m-flash','canary-1b-flash')]
    [string]$Model = 'canary-180m-flash',
    [switch]$SkipBuild,
    [switch]$Install,
    [string]$Out = 'target\EVA01-App'
)
$ErrorActionPreference='Stop'

function Assert-Success($message) { if ($LASTEXITCODE) { throw $message } }

Push-Location (Split-Path $PSScriptRoot)
try {
    $csc = Join-Path $env:windir 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
    if (!(Test-Path $csc)) { throw 'Se requiere .NET Framework 4.8 x64.' }
    if (!$SkipBuild) {
        cargo build --release --locked -p eva-shell -p eva-worker -p eva-cli -p eva-mcp
        Assert-Success 'Error al compilar EVA01.'
        cargo build --release --locked --manifest-path bins/eva-pilot/Cargo.toml --target-dir target/pilot
        Assert-Success 'Error al compilar eva-pilot.'
    }
    $dest = (New-Item -ItemType Directory -Force $Out).FullName

    # La píldora: WinForms, con el compilador que trae Windows.
    $art = 'bins\eva-windows\Assets'
    $assets = @("/win32icon:$art\EVA01.ico")
    foreach ($name in 'EVA01.ico','Recording.ico','Busy.ico','Reactions.png') { $assets += "/resource:$art\$name,$name" }
    & $csc /nologo /target:winexe /platform:x64 /codepage:65001 /optimize+ "/out:$dest\eva-island.exe" /r:System.Web.Extensions.dll @assets bins\eva-windows\*.cs
    Assert-Success 'Error al compilar la píldora.'

    Copy-Item target\release\eva-shell.exe "$dest\EVA01.exe" -Force
    Copy-Item target\release\eva-worker.exe,target\release\eva.exe,target\release\eva-mcp.exe,target\release\DirectML.dll $dest -Force
    Copy-Item target\pilot\release\eva-pilot.exe $dest -Force
    Copy-Item LICENSE,THIRD_PARTY_NOTICES.md,"$art\EVA01.ico" $dest -Force

    if ($InstallVoice) {
        if (!$SkipBuild) {
            cargo build --release --locked --manifest-path bins/eva-voice/Cargo.toml --target-dir target/voice
            Assert-Success 'No se pudo compilar la voz neuronal.'
        }
        $revision = '3cadd1ee6394adea1bd021217a0e650ede09a323'
        foreach ($line in Get-Content "$PSScriptRoot\supertonic.sha256") {
            if ($line -notmatch '^([0-9a-f]{64})  (LICENSE|(?:onnx|voice_styles)/[a-zA-Z0-9_]+\.(?:onnx|json))$') { throw 'Manifiesto de voz inválido.' }
            $hash = $Matches[1]
            $file = $Matches[2]
            $cache = "models/supertonic-3/$file"
            $to = "$dest/models/supertonic-3/$file"
            if ((Test-Path $to) -and (Get-FileHash $to).Hash -eq $hash) { continue }
            New-Item -Force -ItemType Directory (Split-Path $to) | Out-Null
            if ((Test-Path $cache) -and (Get-FileHash $cache).Hash -eq $hash) {
                Copy-Item $cache "$to.part" -Force
            } else {
                curl.exe --proto '=https' --proto-redir '=https' -fsSL --retry 2 -o "$to.part" "https://huggingface.co/Supertone/supertonic-3/resolve/$revision/$file"
                Assert-Success "No se pudo descargar $file."
            }
            if ((Get-FileHash "$to.part").Hash -ne $hash) {throw "SHA-256 incorrecto en $file"}
            Move-Item -LiteralPath "$to.part" -Destination $to -Force
        }
        Copy-Item target\voice\release\eva-voice.exe $dest -Force
    }
    if ($InstallModel) {
        # Junto al programa: EVA01 lo encuentra ahí si no hay otro en la carpeta de datos.
        $env:EVA_SUPPORT_DIR = $dest
        try { & "$dest\eva.exe" model install $Model } finally { Remove-Item Env:EVA_SUPPORT_DIR }
        Assert-Success 'No se pudo instalar el modelo de voz.'
    }
    Write-Host "Paquete: $dest"

    if ($Install) {
        $home01 = Join-Path $env:LOCALAPPDATA 'Programs\EVA01'
        $running = Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.Path -and $_.Path.StartsWith("$home01\", 'OrdinalIgnoreCase') }
        if ($running) { throw 'EVA01 está abierto: ciérralo desde su icono junto al reloj y repite.' }
        New-Item -ItemType Directory -Force $home01 | Out-Null
        Copy-Item "$dest\*" $home01 -Recurse -Force
        # El motor de la primera versión, que ya no se usa.
        Remove-Item "$home01\eva-windows.exe" -ErrorAction SilentlyContinue
        $link = (New-Object -ComObject WScript.Shell).CreateShortcut((Join-Path ([Environment]::GetFolderPath('Programs')) 'EVA01.lnk'))
        $link.TargetPath = "$home01\EVA01.exe"
        $link.WorkingDirectory = $home01
        $link.IconLocation = "$home01\EVA01.ico"
        $link.Save()
        Write-Host "Instalado en $home01"
    }
} finally {
    Pop-Location
}
