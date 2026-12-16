# Scan of the wireless devices on 2.4 GHz dongles (Havit, Redragon, Attack Shark and others), to teach Hawk to
# read their battery. Double-click scripts\scan-dongles.cmd. It ONLY READS: nothing is changed on the devices.
#   1. every HID channel of every USB device: maker, product, VID/PID, usage page, report sizes
#   2. the battery Windows already knows (the same property Windows Settings shows), when there is one
#   3. vendor channels: the feature reports they give when asked to read, and what they send by themselves
#      for a few seconds (move the mouse / press a key while it runs)
#   4. chip families with a known read-only battery query (HaloBattery, MIT): Compx / ATK / VXE (used by many
#      Attack Shark mice), Logitech HID++ (already in Hawk, as a reference)
# The result: scripts\scan-dongles-resultado.txt (no names, messages or personal data). Then git push, or send
# the file, and ask Claude to add what it found.
$ErrorActionPreference = 'Continue'
$out = Join-Path $PSScriptRoot 'scan-dongles-resultado.txt'
Add-Type -TypeDefinition @'
using System; using System.Runtime.InteropServices; using System.Collections.Generic; using System.IO; using System.Text;
using System.Threading.Tasks; using Microsoft.Win32.SafeHandles;
public class HidScan {
  [DllImport("hid.dll")] static extern void HidD_GetHidGuid(out Guid g);
  [DllImport("hid.dll")] static extern bool HidD_GetPreparsedData(SafeFileHandle h, out IntPtr p);
  [DllImport("hid.dll")] static extern bool HidD_FreePreparsedData(IntPtr p);
  [DllImport("hid.dll")] static extern int HidP_GetCaps(IntPtr p, out CAPS c);
  [DllImport("hid.dll")] static extern bool HidD_GetAttributes(SafeFileHandle h, ref ATTR a);
  [DllImport("hid.dll")] static extern bool HidD_GetProductString(SafeFileHandle h, byte[] b, int len);
  [DllImport("hid.dll")] static extern bool HidD_GetManufacturerString(SafeFileHandle h, byte[] b, int len);
  [DllImport("hid.dll")] static extern bool HidD_GetFeature(SafeFileHandle h, byte[] b, int len);
  [DllImport("hid.dll")] static extern bool HidD_GetInputReport(SafeFileHandle h, byte[] b, int len);
  [StructLayout(LayoutKind.Sequential)] public struct ATTR { public int Size; public ushort Vid, Pid, Ver; }
  [StructLayout(LayoutKind.Sequential)] public struct CAPS { public ushort Usage, UsagePage, InLen, OutLen, FeatLen; [MarshalAs(UnmanagedType.ByValArray, SizeConst=17)] public ushort[] r; public ushort a,b,c,d,e,f,g,h,i,j; }
  [DllImport("cfgmgr32.dll", CharSet=CharSet.Unicode)] static extern int CM_Get_Device_Interface_List_SizeW(out int len, ref Guid g, string id, int flags);
  [DllImport("cfgmgr32.dll", CharSet=CharSet.Unicode)] static extern int CM_Get_Device_Interface_ListW(ref Guid g, string id, char[] buf, int len, int flags);
  [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)] static extern SafeFileHandle CreateFileW(string p, uint acc, uint share, IntPtr sa, uint disp, uint flags, IntPtr t);

  public class Col { public string Path, Product = "", Maker = ""; public ushort Vid, Pid, Page, Usage, InLen, OutLen, FeatLen; public bool CanRW; }

  public static List<string> Paths() { Guid g; HidD_GetHidGuid(out g); int n; CM_Get_Device_Interface_List_SizeW(out n, ref g, null, 0); var b = new char[n]; CM_Get_Device_Interface_ListW(ref g, null, b, n, 0); var l = new List<string>(); foreach (var s in new string(b).Split('\0')) if (s.Length > 0) l.Add(s); return l; }
  static string Str(byte[] b) { var s = Encoding.Unicode.GetString(b); int z = s.IndexOf('\0'); return (z >= 0 ? s.Substring(0, z) : s).Trim(); }

  public static Col Info(string path) {
    var h = CreateFileW(path, 0, 3, IntPtr.Zero, 3, 0, IntPtr.Zero); // 0 = query only: works on keyboards / mice too
    if (h.IsInvalid) return null;
    var c = new Col { Path = path };
    var a = new ATTR { Size = Marshal.SizeOf(typeof(ATTR)) }; if (HidD_GetAttributes(h, ref a)) { c.Vid = a.Vid; c.Pid = a.Pid; }
    var b = new byte[512]; if (HidD_GetProductString(h, b, b.Length)) c.Product = Str(b);
    b = new byte[512]; if (HidD_GetManufacturerString(h, b, b.Length)) c.Maker = Str(b);
    IntPtr p; if (HidD_GetPreparsedData(h, out p)) { CAPS k; HidP_GetCaps(p, out k); HidD_FreePreparsedData(p); c.Page = k.UsagePage; c.Usage = k.Usage; c.InLen = k.InLen; c.OutLen = k.OutLen; c.FeatLen = k.FeatLen; }
    h.Close();
    var rw = CreateFileW(path, 0xC0000000, 3, IntPtr.Zero, 3, 0, IntPtr.Zero); c.CanRW = !rw.IsInvalid; rw.Close();
    return c;
  }
  // GET feature report <id> (read-only); null if the device refuses
  public static byte[] Feature(Col c, byte id) {
    if (c.FeatLen == 0) return null;
    var h = CreateFileW(c.Path, 0xC0000000, 3, IntPtr.Zero, 3, 0, IntPtr.Zero); if (h.IsInvalid) return null;
    var b = new byte[c.FeatLen]; b[0] = id; bool ok = HidD_GetFeature(h, b, b.Length); h.Close(); return ok ? b : null;
  }
  public static byte[] Input(Col c, byte id) {
    if (c.InLen == 0) return null;
    var h = CreateFileW(c.Path, 0xC0000000, 3, IntPtr.Zero, 3, 0, IntPtr.Zero); if (h.IsInvalid) return null;
    var b = new byte[c.InLen]; b[0] = id; bool ok = HidD_GetInputReport(h, b, b.Length); h.Close(); return ok ? b : null;
  }
  // optionally write one output report, then collect the input reports that arrive within ms
  public static List<byte[]> Talk(Col c, byte[] send, int ms, int max) {
    var got = new List<byte[]>();
    if (c.InLen == 0) return got;
    var h = CreateFileW(c.Path, 0xC0000000, 3, IntPtr.Zero, 3, 0x40000000, IntPtr.Zero); if (h.IsInvalid) return got;
    using (var s = new FileStream(h, FileAccess.ReadWrite, 64, true)) {
      try {
        if (send != null && c.OutLen > 0) { var o = new byte[c.OutLen]; Array.Copy(send, o, Math.Min(send.Length, o.Length)); s.Write(o, 0, o.Length); }
        var end = DateTime.UtcNow.AddMilliseconds(ms);
        while (got.Count < max) {
          var left = (int)(end - DateTime.UtcNow).TotalMilliseconds; if (left <= 0) break;
          var b = new byte[c.InLen]; var t = s.ReadAsync(b, 0, b.Length);
          if (!t.Wait(left)) break;
          got.Add(b);
        }
      } catch { }
    }
    return got;
  }
}
'@
$lines = New-Object System.Collections.Generic.List[string]
function W($s) { $lines.Add($s); Write-Host $s }
function Hex($b) { if ($null -eq $b) { return '-' } (($b | Select-Object -First 32) | ForEach-Object { $_.ToString('X2') }) -join ' ' }

W "Hawk - scan de dongles $(Get-Date -Format 'yyyy-MM-dd HH:mm')  Windows $([Environment]::OSVersion.Version)"
W "Somente leitura. Mexa o mouse e aperte teclas de vez em quando enquanto roda."
W ""
$cols = foreach ($p in [HidScan]::Paths()) { $c = [HidScan]::Info($p); if ($c) { $c } }
$byDev = $cols | Group-Object { '{0:X4}:{1:X4}' -f $_.Vid, $_.Pid }
# Compx / ATK / VXE frame (17 bytes, report 0x08, command 0x04 = read battery; checksum = 0x55 - sum of bytes 0..15)
function AtkFrame { $f = New-Object byte[] 17; $f[0] = 0x08; $f[1] = 0x04; $sum = 0; for ($i = 0; $i -lt 16; $i++) { $sum += $f[$i] }; $f[16] = [byte]((0x55 - $sum) -band 0xFF); ,$f }
$atkVids = 0x3554, 0x373B, 0x3710, 0x1D57, 0x25A7, 0x248A, 0x093A

foreach ($g in $byDev) {
  $first = $g.Group[0]
  W ("=== {0}  fabricante='{1}'  produto='{2}'  canais={3}" -f $g.Name, $first.Maker, $first.Product, $g.Count)
  # the battery Windows Settings shows, on any node of this device
  $vp = $g.Name -split ':'
  $bat = Get-PnpDevice -PresentOnly -ErrorAction SilentlyContinue | Where-Object { $_.InstanceId -match "VID_$($vp[0])&PID_$($vp[1])" } | ForEach-Object {
    (Get-PnpDeviceProperty -InstanceId $_.InstanceId -KeyName '{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2' -ErrorAction SilentlyContinue).Data } | Where-Object { $_ -ne $null } | Select-Object -First 1
  if ($bat -ne $null) { W "  bateria pelo Windows: $bat%" }
  foreach ($c in $g.Group) {
    W ("  canal page={0:X4} usage={1:X4} in={2} out={3} feature={4} leitura/escrita={5}" -f $c.Page, $c.Usage, $c.InLen, $c.OutLen, $c.FeatLen, $c.CanRW)
    if (-not $c.CanRW) { continue }
    $vendor = $c.Page -ge 0xFF00
    $batteryPage = $c.Page -eq 0x85 -or $c.Page -eq 0x84 -or ($c.Page -eq 0x06 -and $c.Usage -eq 0x20)
    if (-not ($vendor -or $batteryPage)) { continue }
    if ($c.Vid -eq 0x046D) { W "    (Logitech: o Hawk já lê pelo HID++)"; continue }
    foreach ($id in 0..8) { $r = [HidScan]::Feature($c, [byte]$id); if ($r) { W ("    feature {0}: {1}" -f $id, (Hex $r)) } }
    foreach ($id in 0..8) { $r = [HidScan]::Input($c, [byte]$id); if ($r) { W ("    input {0}: {1}" -f $id, (Hex $r)) } }
    $heard = [HidScan]::Talk($c, $null, 3000, 6)
    foreach ($r in $heard) { W ("    enviou sozinho: {0}" -f (Hex $r)) }
    if ($atkVids -contains $c.Vid -and $c.OutLen -eq 17) {
      $rep = [HidScan]::Talk($c, (AtkFrame), 1500, 4)
      if ($rep.Count) { foreach ($r in $rep) { W ("    resposta Compx/ATK (bateria byte 6, carregando byte 7): {0}" -f (Hex $r)) } } else { W "    Compx/ATK: sem resposta" }
    }
  }
  W ""
}
W "Fim. Arquivo: $out"
$lines | Set-Content -Path $out -Encoding utf8
