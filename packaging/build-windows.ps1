[CmdletBinding()]
param(
    [switch]$InstallModel,
    [ValidateSet('canary-180m-flash','canary-1b-flash')]
    [string]$Model = 'canary-180m-flash',
    [switch]$SkipBuild
)
$ErrorActionPreference='Stop'
Push-Location (Split-Path $PSScriptRoot)
try {
    $fw = Join-Path $env:windir 'Microsoft.NET\Framework64\v4.0.30319'
    if (!(Test-Path "$fw\csc.exe")) { throw 'Se requiere .NET Framework 4.8 x64.' }
    if (!$SkipBuild) {
        cargo build --release --locked -p eva-windows
        if ($LASTEXITCODE) { throw 'Error al compilar el motor de voz.' }
    }
    $dest = (New-Item -ItemType Directory -Force 'target\EVA01-Setup').FullName
    $refs = @("/r:$fw\WPF\UIAutomationClient.dll", "/r:$fw\WPF\UIAutomationTypes.dll", "/r:$fw\WPF\WindowsBase.dll", '/r:System.Web.Extensions.dll','/r:System.Security.dll')
    $art = 'bins\eva-windows\Assets'
    $assets = @("/win32icon:$art\EVA01.ico")
    foreach ($name in 'EVA01.ico','Recording.ico','Busy.ico','Reactions.png') {
        $assets += "/resource:$art\$name,$name"
    }
    Copy-Item "$art\EVA01.ico" -Destination $dest -Force
    & "$fw\csc.exe" /nologo /target:winexe /main:Tray /platform:x64 /codepage:65001 /optimize+ "/out:$dest\EVA01.exe" @refs @assets bins\eva-windows\*.cs
    if ($LASTEXITCODE) { throw 'Error al compilar la bandeja.' }
    & "$fw\csc.exe" /nologo /target:exe /main:Mcp /platform:x64 /codepage:65001 /optimize+ "/out:$dest\eva-mcp.exe" @refs @assets bins\eva-windows\*.cs
    if ($LASTEXITCODE) { throw 'Error al compilar la bandeja de Windows.' }
    Copy-Item target\release\eva-windows.exe,target\release\DirectML.dll -Destination $dest -Force
    Copy-Item LICENSE,THIRD_PARTY_NOTICES.md -Destination $dest -Force
    if ($InstallModel) {
        $dir = (New-Item -ItemType Directory -Force "$dest\models\$Model").FullName
        $manifest = & "$dest\eva-windows.exe" manifest $Model | ConvertFrom-Json
        if ($LASTEXITCODE -or !$manifest) { throw 'No se pudo leer el manifiesto.' }
        foreach ($item in $manifest) {
            $file = Join-Path $dir $item.name
            if ((Test-Path $file) -and (Get-FileHash $file).Hash -eq $item.sha256) { continue }
            $cache = Join-Path "models\$Model" $item.name
            if ((Test-Path $cache) -and (Get-FileHash $cache).Hash -eq $item.sha256) {
                Copy-Item $cache "$file.part" -Force
            } else {
                & "$env:windir\System32\curl.exe" --proto '=https' --proto-redir '=https' -fSL --retry 3 -o "$file.part" $item.url
                if ($LASTEXITCODE) { throw "Descarga fallida: $file" }
            }
            if ((Get-FileHash "$file.part").Hash -ne $item.sha256) { throw "SHA-256 incorrecto: $file" }
            Move-Item -LiteralPath "$file.part" -Destination $file -Force
        }
    }
    Write-Host "Paquete: $dest\EVA01.exe"
} finally {
    Pop-Location
}
