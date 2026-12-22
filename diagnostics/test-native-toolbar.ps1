param([string]$BaseUrl = 'http://127.0.0.1:8765', [string]$ExecutablePath = '', [switch]$SkipKeyboard)

$ErrorActionPreference = 'Stop'
Add-Type @'
using System;
using System.Text;
using System.Runtime.InteropServices;
public class NativeToolbarTest {
    public static IntPtr Target;
    public delegate bool EnumProc(IntPtr hwnd, IntPtr data);
    [DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr hwnd, int id);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern bool SetWindowText(IntPtr hwnd, string text);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr hwnd, StringBuilder text, int max);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassName(IntPtr hwnd, StringBuilder text, int max);
    [DllImport("user32.dll")] public static extern IntPtr SendMessage(IntPtr hwnd, uint msg, IntPtr wp, IntPtr lp);
    [DllImport("user32.dll")] public static extern bool EnumChildWindows(IntPtr hwnd, EnumProc callback, IntPtr data);
    [DllImport("user32.dll")] public static extern bool IsWindowEnabled(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll", SetLastError=true)] public static extern bool AttachThreadInput(uint from, uint to, bool attach);
    [DllImport("user32.dll")] public static extern bool BringWindowToTop(IntPtr hwnd);
    [DllImport("kernel32.dll")] public static extern uint GetCurrentThreadId();
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hwnd, IntPtr pid);
    [DllImport("user32.dll")] public static extern bool GetGUIThreadInfo(uint thread, ref GUITHREADINFO info);
    [DllImport("user32.dll")] public static extern uint SendInput(uint count, INPUT[] inputs, int size);
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)] public struct GUITHREADINFO { public uint Size, Flags; public IntPtr Active, Focus, Capture, MenuOwner, MoveSize, Caret; public RECT CaretRect; }
    [StructLayout(LayoutKind.Sequential)] public struct MOUSEINPUT { public int X,Y; public uint Data,Flags,Time; public UIntPtr Extra; }
    [StructLayout(LayoutKind.Sequential)] public struct KEYBDINPUT { public ushort Key,Scan; public uint Flags,Time; public UIntPtr Extra; }
    [StructLayout(LayoutKind.Explicit)] public struct UNION { [FieldOffset(0)] public MOUSEINPUT Mouse; [FieldOffset(0)] public KEYBDINPUT Key; }
    [StructLayout(LayoutKind.Sequential)] public struct INPUT { public uint Type; public UNION Data; }
    public static string Text(IntPtr hwnd) { var s = new StringBuilder(4096); GetWindowText(hwnd,s,s.Capacity); return s.ToString(); }
    public static void Activate(IntPtr hwnd) {
        uint current = GetCurrentThreadId();
        uint foreground = GetWindowThreadProcessId(GetForegroundWindow(),IntPtr.Zero);
        uint target = GetWindowThreadProcessId(hwnd,IntPtr.Zero);
        bool attached = current != foreground && AttachThreadInput(current,foreground,true);
        bool targetAttached = current != target && AttachThreadInput(current,target,true);
        try { BringWindowToTop(hwnd); SetForegroundWindow(hwnd); }
        finally { if (targetAttached) AttachThreadInput(current,target,false); if (attached) AttachThreadInput(current,foreground,false); }
    }
    public static IntPtr Focus(IntPtr parent) {
        var info = new GUITHREADINFO(); info.Size = (uint)Marshal.SizeOf(info);
        if (!GetGUIThreadInfo(GetWindowThreadProcessId(parent,IntPtr.Zero),ref info)) throw new Exception("GetGUIThreadInfo failed");
        return info.Focus;
    }
    public static int WebviewCount(IntPtr parent) {
        int count = 0;
        EnumChildWindows(parent, delegate(IntPtr hwnd, IntPtr data) { var s = new StringBuilder(256); GetClassName(hwnd,s,s.Capacity); if (s.ToString() == "WRY_WEBVIEW") count++; return true; }, IntPtr.Zero);
        return count;
    }
    public static void Keys(ushort[] keys) {
        if (GetForegroundWindow() != Target) throw new Exception("La fenêtre de test n'est plus au premier plan : saisie annulée.");
        var inputs = new INPUT[keys.Length * 2];
        for (int i=0; i<keys.Length; i++) {
            inputs[i].Type=1; inputs[i].Data.Key.Key=keys[i];
            inputs[keys.Length+i].Type=1; inputs[keys.Length+i].Data.Key.Key=keys[keys.Length-1-i]; inputs[keys.Length+i].Data.Key.Flags=2;
        }
        if (SendInput((uint)inputs.Length,inputs,Marshal.SizeOf(typeof(INPUT))) != inputs.Length) throw new Exception("SendInput failed");
    }
}
'@

$info = New-Object System.Diagnostics.ProcessStartInfo
$info.FileName = (Resolve-Path (Join-Path $PSScriptRoot '..\target\release\SimulNavigator.exe')).Path
if ($ExecutablePath) { $info.FileName = (Resolve-Path $ExecutablePath).Path }
$info.UseShellExecute = $false
$info.CreateNoWindow = $true
$info.EnvironmentVariables['WEBVIEW2_USER_DATA_FOLDER'] = Join-Path 'C:\Windows\Temp\opencode' ('native-toolbar-test-' + (Get-Date -Format 'yyyyMMdd-HHmmss'))
$process = [System.Diagnostics.Process]::Start($info)
$checks = [System.Collections.Generic.List[string]]::new()

function Wait-Check([string]$Name, [scriptblock]$Check, [int]$Timeout = 20) {
    $deadline = [DateTime]::UtcNow.AddSeconds($Timeout)
    do {
        $process.Refresh()
        if ($process.HasExited) { throw 'Le navigateur a quitté le test.' }
        if (& $Check) { $checks.Add($Name); Write-Host "OK : $Name"; return }
        Start-Sleep -Milliseconds 100
    } while ([DateTime]::UtcNow -lt $deadline)
    throw "Échec : $Name ; titre=$($process.MainWindowTitle) ; saisie=$([NativeToolbarTest]::Text($address)) ; statut=$([NativeToolbarTest]::Text($status))"
}
function Click([int]$Id) {
    $button = [NativeToolbarTest]::GetDlgItem($window, $Id)
    if (![NativeToolbarTest]::IsWindowEnabled($button)) { throw "Bouton $Id désactivé" }
    $null = [NativeToolbarTest]::SendMessage($button, 0xF5, [IntPtr]::Zero, [IntPtr]::Zero)
}
function Enter-Address([string]$Url, [switch]$Keyboard) {
    $null = [NativeToolbarTest]::SetWindowText($address, $Url)
    if ($Keyboard) { [NativeToolbarTest]::Keys(@(13)) } else { Click 1003 }
}
function Wait-Page([string]$Name) {
    Wait-Check "Page $Name chargée" { $process.MainWindowTitle -like "Test $Name*" -and [NativeToolbarTest]::Text($status) -eq 'Page chargée' }
}
function Check-Reload([string]$Name, [scriptblock]$Action) {
    $before = [int](Invoke-WebRequest "$BaseUrl/count/b" -UseBasicParsing).Content
    & $Action
    Wait-Check $Name { [int](Invoke-WebRequest "$BaseUrl/count/b" -UseBasicParsing).Content -gt $before }
    Wait-Page 'B'
}

try {
    $null = $process.WaitForInputIdle(30000)
    Wait-Check 'Fenêtre initialisée' { $process.MainWindowHandle -ne 0 -and $process.MainWindowTitle -like 'Accueil*' }
    $window = $process.MainWindowHandle
    $address = [NativeToolbarTest]::GetDlgItem($window, 1001)
    $engine = [NativeToolbarTest]::GetDlgItem($window, 1002)
    $status = [NativeToolbarTest]::GetDlgItem($window, 1004)
    Wait-Check 'Accueil et IDs natifs' { $status -ne [IntPtr]::Zero -and $process.MainWindowTitle -like 'Accueil*' }
    Wait-Check 'Une seule WebView' { [NativeToolbarTest]::WebviewCount($window) -eq 1 }
    [NativeToolbarTest]::Target = $window
    Enter-Address "$BaseUrl/a"
    Wait-Page 'A'
    Enter-Address "$BaseUrl/b"
    Wait-Page 'B'
    Click 1010
    Wait-Page 'A'
    Click 1011
    Wait-Page 'B'
    Check-Reload 'Bouton Actualiser recharge réellement la page' { Click 1012 }
    if (!$SkipKeyboard) {
    $shell = New-Object -ComObject WScript.Shell
    $null = $shell.AppActivate($process.Id)
    [NativeToolbarTest]::Activate($window)
    Wait-Check 'Fenêtre de test au premier plan' { [NativeToolbarTest]::GetForegroundWindow() -eq $window }
    [NativeToolbarTest]::Keys(@(17, 76))
    Wait-Check 'Ctrl+L donne le focus au champ' { [NativeToolbarTest]::Focus($window) -eq $address }
    Enter-Address "$BaseUrl/a" -Keyboard
    Wait-Page 'A'
    Enter-Address "$BaseUrl/b"
    Wait-Page 'B'
    [NativeToolbarTest]::Keys(@(18, 37))
    Wait-Page 'A'
    [NativeToolbarTest]::Keys(@(18, 39))
    Wait-Page 'B'
    Check-Reload 'F5 recharge réellement la page' { [NativeToolbarTest]::Keys(@(116)) }
    Check-Reload 'Ctrl+R recharge réellement la page' { [NativeToolbarTest]::Keys(@(17, 82)) }
    [NativeToolbarTest]::Keys(@(17, 76))
    Wait-Check 'Ctrl+L depuis la page web' { [NativeToolbarTest]::Focus($window) -eq $address }
    [NativeToolbarTest]::Keys(@(9))
    Wait-Check 'Tab vers le choix du moteur' { [NativeToolbarTest]::Focus($window) -eq $engine }
    [NativeToolbarTest]::Keys(@(9))
    Wait-Check 'Tab vers Rechercher' { [NativeToolbarTest]::Focus($window) -eq [NativeToolbarTest]::GetDlgItem($window,1003) }
    [NativeToolbarTest]::Keys(@(16, 9))
    Wait-Check 'Maj+Tab vers le moteur' { [NativeToolbarTest]::Focus($window) -eq $engine }
    }
    Enter-Address 'javascript:alert(1)'
    Wait-Check 'Adresse interdite refusée et saisie conservée' { [NativeToolbarTest]::Text($address) -eq 'javascript:alert(1)' -and [NativeToolbarTest]::Text($status) -like 'Seules les adresses HTTP*' }
    Enter-Address "$BaseUrl/a"
    Wait-Page 'A'
    Click 1013
    Wait-Check 'Bouton Accueil' { $process.MainWindowTitle -like 'Accueil*' -and [NativeToolbarTest]::Text($address) -eq '' }
    if (!$SkipKeyboard) {
    Enter-Address "$BaseUrl/b"
    Wait-Page 'B'
    [NativeToolbarTest]::Keys(@(18, 36))
    Wait-Check 'Alt+Début vers Accueil' { $process.MainWindowTitle -like 'Accueil*' -and [NativeToolbarTest]::Text($address) -eq '' }
    }
    foreach ($item in @(@(0,'www.google.com'), @(1,'www.bing.com'))) {
        $null = [NativeToolbarTest]::SendMessage($engine,0x14E,[IntPtr]$item[0],[IntPtr]::Zero)
        Enter-Address 'apprendre Rust'
        $domain = $item[1]
        Wait-Check "Recherche avec $domain" { [NativeToolbarTest]::Text($address) -like "https://$domain/*" }
        Click 1013
        Wait-Check 'Retour à Accueil après recherche' { $process.MainWindowTitle -like 'Accueil*' }
    }
    $report = [PSCustomObject]@{ TestedAt=(Get-Date).ToString('o'); Executable=$info.FileName; KeyboardMode=if ($SkipKeyboard) { 'Not tested: interactive foreground unavailable' } else { 'SendInput' }; WebViews=[NativeToolbarTest]::WebviewCount($window); Checks=$checks.ToArray() }
    $report | ConvertTo-Json -Depth 4 | Set-Content (Join-Path $PSScriptRoot 'native-toolbar-test-results.json') -Encoding UTF8
} finally {
    if (!$process.HasExited) {
        $null = $process.CloseMainWindow()
        if (!$process.WaitForExit(10000)) { Stop-Process -Id $process.Id -ErrorAction SilentlyContinue }
    }
}
