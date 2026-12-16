# Puts the full application manifest into hawk.exe (run after the Rust build, before the installer is made).
# Built with the GNU toolchain, the linker keeps only Rust's minimal manifest and drops Tauri's ("multiple
# non-default manifests"). Without it Windows treats Hawk as an old program: no Windows 10/11 compatibility,
# no modern controls, no per-monitor DPI, and the transparent notch window gets a title bar painted on it.
param([string]$exe = "$env:LOCALAPPDATA\hawk-build\release\hawk.exe")
$ErrorActionPreference = 'Stop'
$manifest = @'
<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0" xmlns:asmv3="urn:schemas-microsoft-com:asm.v3">
  <dependency>
    <dependentAssembly>
      <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
    </dependentAssembly>
  </dependency>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
      <supportedOS Id="{1f676c76-80e1-4239-95bb-83d0f6d0da78}"/>
      <supportedOS Id="{4a2f28e3-53b9-4441-ba9c-d69d4a4a6e38}"/>
      <supportedOS Id="{35138b9a-5d96-4fbd-8e2d-a2440225f93a}"/>
    </application>
  </compatibility>
  <asmv3:application>
    <asmv3:windowsSettings xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
      <longPathAware>true</longPathAware>
    </asmv3:windowsSettings>
  </asmv3:application>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v2">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
</assembly>
'@
Add-Type @'
using System; using System.Runtime.InteropServices; using System.Collections.Generic;
public class Res {
  public delegate bool EnumLang(IntPtr h, IntPtr type, IntPtr name, ushort lang, IntPtr p);
  [DllImport("kernel32.dll", SetLastError=true, CharSet=CharSet.Unicode)] public static extern IntPtr LoadLibraryEx(string f, IntPtr h, uint flags);
  [DllImport("kernel32.dll")] public static extern bool FreeLibrary(IntPtr h);
  [DllImport("kernel32.dll")] public static extern bool EnumResourceLanguages(IntPtr h, IntPtr type, IntPtr name, EnumLang cb, IntPtr p);
  [DllImport("kernel32.dll", SetLastError=true, CharSet=CharSet.Unicode)] public static extern IntPtr BeginUpdateResource(string f, bool del);
  [DllImport("kernel32.dll", SetLastError=true)] public static extern bool UpdateResource(IntPtr h, IntPtr type, IntPtr name, ushort lang, byte[] data, uint size);
  [DllImport("kernel32.dll", SetLastError=true)] public static extern bool EndUpdateResource(IntPtr h, bool discard);
  public static List<ushort> Langs(string f) {
    var l = new List<ushort>();
    IntPtr m = LoadLibraryEx(f, IntPtr.Zero, 0x2); // LOAD_LIBRARY_AS_DATAFILE
    if (m == IntPtr.Zero) return l;
    EnumResourceLanguages(m, (IntPtr)24, (IntPtr)1, (h, t, n, lang, p) => { l.Add(lang); return true; }, IntPtr.Zero);
    FreeLibrary(m);
    return l;
  }
}
'@
$langs = [Res]::Langs($exe)
$u = [Res]::BeginUpdateResource($exe, $false)
if ($u -eq [IntPtr]::Zero) { throw "BeginUpdateResource failed: $([Runtime.InteropServices.Marshal]::GetLastWin32Error())" }
foreach ($l in $langs) { [void][Res]::UpdateResource($u, [IntPtr]24, [IntPtr]1, $l, $null, 0) } # remove the old one(s)
$bytes = [Text.Encoding]::UTF8.GetBytes($manifest)
if (-not [Res]::UpdateResource($u, [IntPtr]24, [IntPtr]1, 1033, $bytes, [uint32]$bytes.Length)) { throw 'UpdateResource failed' }
if (-not [Res]::EndUpdateResource($u, $false)) { throw "EndUpdateResource failed: $([Runtime.InteropServices.Marshal]::GetLastWin32Error())" }
"manifest: replaced $($langs.Count) old, now Windows 10/11 + PerMonitorV2 + Common-Controls 6 ($exe)"
