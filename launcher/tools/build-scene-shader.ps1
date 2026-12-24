# m3ll0w's Better Larp: builds the launcher window's picture-and-glass shader (hlsl/scene.hlsl) with the Windows SDK's compiler.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$dxc = if ($env:DXC) { $env:DXC } else { (Get-ChildItem 'C:\Program Files (x86)\Windows Kits\10\bin\10.*\x64\dxc.exe' | Sort-Object FullName | Select-Object -Last 1).FullName }
& $dxc --version
# And the interface's pixel shader (hlsl/ui.hlsl); its hash is in crates/larp-ui-d3d12/dxil/SHA256SUMS and ui-rev.lock.
$scene = 'apps\larp-launcher\dxil'
foreach ($s in @(@('vs_scene', 'vs_6_0', "$scene\scene_vs", 'scene'), @('ps_scene', 'ps_6_0', "$scene\scene_ps", 'scene'), @('ps_ui', 'ps_6_0', 'crates\larp-ui-d3d12\dxil\ui_ps', 'ui', '-Qstrip_reflect'),
    @('vs_figure', 'vs_6_0', "$scene\figure_vs", 'figure'), @('ps_figure', 'ps_6_0', "$scene\figure_ps", 'figure'), @('vs_lay', 'vs_6_0', "$scene\figure_lay_vs", 'figure'), @('ps_lay', 'ps_6_0', "$scene\figure_lay_ps", 'figure'))) {
    & $dxc -nologo -T $s[1] -E $s[0] -HV 2021 -O3 -Qstrip_debug @($s | Select-Object -Skip 4) -Fo "$root\$($s[2]).dxil" "$root\hlsl\$($s[3]).hlsl"
    if ($LASTEXITCODE -ne 0) { throw "DXC exited with $LASTEXITCODE" }
}
