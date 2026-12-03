# Аварийно выключить CryGUARD — даже если программы и службы уже нет.
#   powershell -ExecutionPolicy Bypass -File emergency-off.ps1     (от администратора)
#
# Удаляет отметку «включено» (чтобы служба не вернула правила) и все правила
# CryGUARD из сетевого экрана Windows по их известным ключам.
$ErrorActionPreference = 'Stop'

$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole(
    [Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $admin) {
    Start-Process powershell.exe -Verb RunAs -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$PSCommandPath`"")
    exit
}

Remove-Item (Join-Path $env:ProgramData 'CryGUARD\on') -Force -ErrorAction SilentlyContinue

if (-not ('CryGuardOff' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;

public static class CryGuardOff {
    [DllImport("fwpuclnt.dll", CharSet = CharSet.Unicode)]
    static extern uint FwpmEngineOpen0(string server, uint authn, IntPtr ident, IntPtr session, out IntPtr engine);
    [DllImport("fwpuclnt.dll")] static extern uint FwpmEngineClose0(IntPtr engine);
    [DllImport("fwpuclnt.dll")] static extern uint FwpmFilterDeleteByKey0(IntPtr engine, ref Guid key);
    [DllImport("fwpuclnt.dll")] static extern uint FwpmSubLayerDeleteByKey0(IntPtr engine, ref Guid key);
    [DllImport("fwpuclnt.dll")] static extern uint FwpmProviderDeleteByKey0(IntPtr engine, ref Guid key);

    public static int Remove() {
        IntPtr h;
        uint r = FwpmEngineOpen0(null, 10, IntPtr.Zero, IntPtr.Zero, out h);
        if (r != 0) throw new Exception("сетевой экран Windows не открылся: 0x" + r.ToString("X8"));
        int removed = 0;
        try {
            // Ключи фильтров CryGUARD: база + номер (см. src/wfp.rs).
            for (int i = 0; i < 512; i++) {
                Guid g = new Guid("5f1c9a2e-7b3d-4c6a-9e81-2d4f6a8b" + i.ToString("x4"));
                if (FwpmFilterDeleteByKey0(h, ref g) == 0) removed++;
            }
            Guid sub = new Guid("4b7d1e93-c26a-4f58-a3e0-7d915b2c8f46");
            FwpmSubLayerDeleteByKey0(h, ref sub);
            Guid prov = new Guid("9c4e2f71-3a85-4b6d-8e17-c2a9f0d3b6e4");
            FwpmProviderDeleteByKey0(h, ref prov);
        } finally {
            FwpmEngineClose0(h);
        }
        return removed;
    }
}
'@
}

$n = [CryGuardOff]::Remove()
Write-Host "CryGUARD выключен: снято правил — $n. Интернет работает без VPN."
