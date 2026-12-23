# m3ll0w's Better Larp: builds the launcher window's picture-and-glass shader (hlsl/scene.hlsl) with the Windows SDK's compiler.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$dxc = if ($env:DXC) { $env:DXC } else { (Get-ChildItem 'C:\Program Files (x86)\Windows Kits\10\bin\10.*\x64\dxc.exe' | Sort-Object FullName | Select-Object -Last 1).FullName }
& $dxc --version
foreach ($s in @(@('vs_scene', 'vs_6_0', 'scene_vs'), @('ps_scene', 'ps_6_0', 'scene_ps'))) {
    & $dxc -nologo -T $s[1] -E $s[0] -HV 2021 -O3 -Qstrip_debug -Fo "$root\apps\larp-launcher\dxil\$($s[2]).dxil" "$root\hlsl\scene.hlsl"
    if ($LASTEXITCODE -ne 0) { throw "DXC exited with $LASTEXITCODE" }
}
