param([string]$ExecutablePath = '')

# Pages et battements JavaScript locaux, profil isolé, aucun clavier global ni compte réel.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type @'
using System;
using System.Collections.Concurrent;
using System.IO;
using System.Net;
using System.Net.Sockets;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
public static class WebLifecycleTest {
    static TcpListener server;
    static volatile bool stopped;
    static ConcurrentDictionary<string,int> ticks = new ConcurrentDictionary<string,int>();
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr hwnd,uint msg,IntPtr wp,IntPtr lp);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hwnd,int command);
    [DllImport("user32.dll")] public static extern bool EnumChildWindows(IntPtr hwnd,EnumProc callback,IntPtr data);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr hwnd,StringBuilder text,int max);
    [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr hwnd,out RECT rect);
    struct RECT { public int Left,Top,Right,Bottom; }
    public static void ScrollDown(IntPtr hwnd) {
        RECT rect; GetClientRect(hwnd,out rect);
        int point=((rect.Bottom*2/3)<<16)|(rect.Right/2);
        PostMessage(hwnd,0x200,IntPtr.Zero,(IntPtr)point);
        PostMessage(hwnd,0x20A,(IntPtr)(-360<<16),IntPtr.Zero);
    }
    public delegate bool EnumProc(IntPtr hwnd,IntPtr data);
    public static int Webviews(IntPtr hwnd) {
        int count=0;
        EnumChildWindows(hwnd,delegate(IntPtr child,IntPtr data) {
            var name=new StringBuilder(256); GetClassName(child,name,name.Capacity);
            if (name.ToString()=="WRY_WEBVIEW") count++;
            return true;
        },IntPtr.Zero);
        return count;
    }
    public static IntPtr Webview(IntPtr hwnd) {
        IntPtr found=IntPtr.Zero;
        EnumChildWindows(hwnd,delegate(IntPtr child,IntPtr data) {
            var name=new StringBuilder(256); GetClassName(child,name,name.Capacity);
            if (name.ToString()=="WRY_WEBVIEW") found=child;
            return true;
        },IntPtr.Zero);
        return found;
    }
    public static int Count(string kind) { int count; return ticks.TryGetValue(kind,out count) ? count : 0; }
    public static int StartServer() {
        stopped=false; server=new TcpListener(IPAddress.Loopback,0); server.Start();
        var thread=new Thread(delegate() {
            while (!stopped) {
                try {
                    var client=server.AcceptTcpClient();
                    ThreadPool.QueueUserWorkItem(delegate(object state) { Serve((TcpClient)state); },client);
                } catch (SocketException) { if (!stopped) throw; }
                  catch (ObjectDisposedException) { if (!stopped) throw; }
            }
        });
        thread.IsBackground=true; thread.Start();
        return ((IPEndPoint)server.LocalEndpoint).Port;
    }
    static void Serve(TcpClient client) {
        try {
            using (client) using (var stream=client.GetStream()) {
                client.ReceiveTimeout=5000;
                var reader=new StreamReader(stream,Encoding.ASCII,false,1024,true);
                var line=reader.ReadLine(); if (line==null) return;
                var route=line.Split(' ')[1].Split('?')[0];
                while (!String.IsNullOrEmpty(reader.ReadLine())) { }
                string html="";
                if (route.StartsWith("/tick/")) {
                    ticks.AddOrUpdate(route.Substring(6),1,delegate(string key,int value) { return value+1; });
                } else {
                    var kind=route.Trim('/');
                    html="<!doctype html><meta charset=utf-8><title>Lifecycle " + kind + "</title><h1>" + kind + "</h1>";
                    if (kind=="frame") html+="<iframe src='/child'></iframe>";
                    if (kind=="video") html+="<canvas id=c width=16 height=16></canvas><video id=v muted width=16 height=16></video><button onclick=\"v.srcObject=c.captureStream(10);setInterval(()=>c.getContext('2d').fillRect(0,0,16,16),100);v.play().then(()=>{document.title='Lifecycle video playing';})\">Lire la vidéo muette</button>";
                    if (kind!="child") html+="<script>setInterval(()=>fetch('/tick/" + kind + "?t='+Date.now(),{cache:'no-store'}).catch(()=>{}),500);</script>";
                }
                var body=Encoding.UTF8.GetBytes(html);
                var header=Encoding.ASCII.GetBytes("HTTP/1.1 200 OK\r\nConnection: close\r\nCache-Control: no-store\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: " + body.Length + "\r\n\r\n");
                stream.Write(header,0,header.Length); stream.Write(body,0,body.Length);
            }
        } catch (IOException) { } catch (SocketException) { }
    }
    public static void StopServer() { stopped=true; if (server!=null) server.Stop(); }
}
'@

if (!$ExecutablePath) { $ExecutablePath = Join-Path $PSScriptRoot '..\target\debug\SimulNavigator.exe' }
$ExecutablePath = (Resolve-Path $ExecutablePath).Path
$profile = Join-Path 'C:\Windows\Temp\opencode' ('web-lifecycle-test-' + [guid]::NewGuid())
$null = New-Item -ItemType Directory -Path $profile
$preferences = Join-Path $profile 'preferences.json'
[IO.File]::WriteAllText($preferences,'{"hide_on_sites":false,"hide_on_videos":false}',[Text.UTF8Encoding]::new($false))
$baseUrl = 'http://127.0.0.1:' + [WebLifecycleTest]::StartServer()
$checks = [System.Collections.Generic.List[string]]::new()
$script:process = $null
$failure = $null

function Find-Control([string]$Name) {
    $script:root=[System.Windows.Automation.AutomationElement]::FromHandle($script:window)
    $condition = [System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::NameProperty,$Name)
    $control=$script:root.FindFirst([System.Windows.Automation.TreeScope]::Descendants,$condition)
    if (!$control) {
        $webview=[WebLifecycleTest]::Webview($script:window)
        if ($webview -ne [IntPtr]::Zero) {
            $webroot=[System.Windows.Automation.AutomationElement]::FromHandle($webview)
            $control=$webroot.FindFirst([System.Windows.Automation.TreeScope]::Descendants,$condition)
        }
    }
    return $control
}
function Wait-Check([string]$CheckName,[scriptblock]$Check,[int]$Timeout=25) {
    $deadline = [DateTime]::UtcNow.AddSeconds($Timeout)
    do {
        $script:process.Refresh()
        if ($script:window) { $null=[WebLifecycleTest]::PostMessage($script:window,0x200,[IntPtr]::Zero,[IntPtr]::Zero) }
        if ($script:process.HasExited) { throw "Application arrêtée : $($script:stderr.GetAwaiter().GetResult())" }
        if (& $Check) { $checks.Add($CheckName); Write-Host "OK : $CheckName"; return }
        Start-Sleep -Milliseconds 120
    } while ([DateTime]::UtcNow -lt $deadline)
    throw "Échec : $CheckName (profil : $profile)"
}
function Click([string]$Name) {
    if ($Name -eq 'Enregistrer') {
        Wait-Check 'Bouton Enregistrer visible après défilement' { if ($null -ne (Find-Control $Name)) { return $true }; [WebLifecycleTest]::ScrollDown($script:window); return $false }
    }
    Wait-Check "Contrôle disponible : $Name" { $control = Find-Control $Name; $control -and $control.Current.IsEnabled }
    (Find-Control $Name).GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
}
function Toggle([string]$Name) {
    Wait-Check "Option disponible : $Name" { $null -ne (Find-Control $Name) }
    (Find-Control $Name).GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern).Toggle()
}
function Toggle-State([string]$Name) {
    $control=Find-Control $Name
    if ($control) { return $control.GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern).Current.ToggleState }
    return $null
}
function Saved-Preferences { Get-Content $preferences -Raw -Encoding UTF8 | ConvertFrom-Json }
function Navigate([string]$Kind) {
    Click 'Navigateur'
    $address = Find-Control 'Recherche ou adresse web'
    $address.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).SetValue("$baseUrl/$Kind")
    $address.SetFocus()
    $null = [WebLifecycleTest]::PostMessage($script:window,0x100,[IntPtr]13,[IntPtr]0x001C0001)
    $null = [WebLifecycleTest]::PostMessage($script:window,0x101,[IntPtr]13,[IntPtr]0xC01C0001)
    Wait-Check "Page locale $Kind active" { $script:process.MainWindowTitle -eq "Lifecycle $Kind — Mini Navigator" -and [WebLifecycleTest]::Count($Kind) -gt 0 } -Timeout 90
}
function Check-Running([string]$Kind,[string]$Name) {
    $before = [WebLifecycleTest]::Count($Kind)
    Wait-Check $Name { [WebLifecycleTest]::Count($Kind) -gt $before } -Timeout 6
}
function Check-Stopped([string]$Kind,[string]$Name) {
    # Laisser finir une requête déjà en vol avant de vérifier trois secondes sans battement.
    Start-Sleep -Seconds 2
    $before = [WebLifecycleTest]::Count($Kind)
    Start-Sleep -Seconds 3
    Wait-Check $Name { [WebLifecycleTest]::Count($Kind) -eq $before } -Timeout 1
}
function Start-Browser {
    $info = [System.Diagnostics.ProcessStartInfo]::new()
    $info.FileName=$ExecutablePath; $info.UseShellExecute=$false; $info.CreateNoWindow=$true
    $info.EnvironmentVariables['MINI_NAVIGATOR_DATA_DIR']=$profile
    $info.EnvironmentVariables['WEBVIEW2_USER_DATA_FOLDER']=$profile
    $info.RedirectStandardError=$true
    $script:process=[System.Diagnostics.Process]::Start($info)
    $script:stderr=$script:process.StandardError.ReadToEndAsync()
    Wait-Check 'Accueil initialisé' { $script:process.MainWindowHandle -ne 0 -and $script:process.MainWindowTitle -like 'Accueil*' } -Timeout 90
    $script:window=$script:process.MainWindowHandle
    $script:root=[System.Windows.Automation.AutomationElement]::FromHandle($script:window)
    Wait-Check 'Aucune WebView2 avant navigation' { [WebLifecycleTest]::Webviews($script:window) -eq 0 }
}
function Stop-Browser {
    if ($script:process -and !$script:process.HasExited) {
        $null=$script:process.CloseMainWindow()
        if (!$script:process.WaitForExit(10000)) { Stop-Process -Id $script:process.Id; throw 'Fermeture normale trop longue.' }
    }
    if ($script:stderr) { $script:stderr.GetAwaiter().GetResult() | Add-Content (Join-Path $profile 'stderr.txt') -Encoding UTF8 }
}

try {
    Start-Browser
    Click 'Settings'
    Wait-Check 'Suspension désactivée par défaut' { (Toggle-State 'Suspendre les pages cachées après 10 secondes') -eq [System.Windows.Automation.ToggleState]::Off }
    Navigate 'plain'
    Wait-Check 'Moteur créé une seule fois' { [WebLifecycleTest]::Webviews($script:window) -eq 1 }
    Click 'Historique'
    Start-Sleep -Seconds 12
    Check-Running 'plain' 'Sans option, la page cachée continue ses traitements'
    Click 'Settings'
    Toggle 'Suspendre les pages cachées après 10 secondes'
    Click 'Enregistrer'
    Wait-Check 'Option suspension sauvegardée' { (Saved-Preferences).suspend_hidden_pages }
    Click 'Navigateur'
    Check-Running 'plain' 'Page reprise avant la seconde mise en arrière-plan'
    Click 'Historique'
    Start-Sleep -Seconds 5
    Check-Running 'plain' 'Pas de suspension avant le délai de 10 secondes'
    Start-Sleep -Seconds 7
    Check-Stopped 'plain' 'Page cachée suspendue : battements JavaScript arrêtés'
    Click 'Navigateur'
    Check-Running 'plain' 'Reprise de la page après réaffichage'
    $null=[WebLifecycleTest]::ShowWindow($script:window,6)
    Start-Sleep -Seconds 12
    Check-Stopped 'plain' 'Minimisation déclenche la suspension'
    $null=[WebLifecycleTest]::ShowWindow($script:window,9)
    Check-Running 'plain' 'Restauration de fenêtre reprend la page'
    Navigate 'frame'
    Click 'Historique'
    Start-Sleep -Seconds 12
    Check-Running 'frame' 'Les cadres excluent la suspension par prudence'
    Navigate 'video'
    Click 'Lire la vidéo muette'
    Wait-Check 'Vidéo muette locale en lecture' { $script:process.MainWindowTitle -eq 'Lifecycle video playing — Mini Navigator' }
    Click 'Historique'
    Start-Sleep -Seconds 12
    Check-Running 'video' 'Un média en lecture empêche la suspension'
    Click 'Settings'
    Click 'Apparence'
    Wait-Check 'Mode léger accessible' { if ($null -ne (Find-Control "Interface légère (moins d'effets et d'animations)")) { return $true }; [WebLifecycleTest]::ScrollDown($script:window); return $false }
    Toggle "Interface légère (moins d'effets et d'animations)"
    Click 'Enregistrer'
    Wait-Check 'Mode léger sauvegardé' { (Saved-Preferences).lightweight_ui }
    Stop-Browser
    Start-Browser
    Click 'Settings'
    Wait-Check 'Suspension conservée après fermeture et redémarrage' { (Toggle-State 'Suspendre les pages cachées après 10 secondes') -eq [System.Windows.Automation.ToggleState]::On }
    Click 'Apparence'
    Wait-Check 'Mode léger accessible après redémarrage' { if ($null -ne (Find-Control "Interface légère (moins d'effets et d'animations)")) { return $true }; [WebLifecycleTest]::ScrollDown($script:window); return $false }
    Wait-Check 'Mode léger conservé après redémarrage' { (Toggle-State "Interface légère (moins d'effets et d'animations)") -eq [System.Windows.Automation.ToggleState]::On }
    Toggle "Interface légère (moins d'effets et d'animations)"
    Click 'Enregistrer'
    Wait-Check 'Retour au mode normal sauvegardé' { !(Saved-Preferences).lightweight_ui }
} catch {
    $failure=$_.Exception.Message
    if ($script:root) {
        $script:root.FindAll([System.Windows.Automation.TreeScope]::Descendants,[System.Windows.Automation.Condition]::TrueCondition) | ForEach-Object {
            @{ Name=$_.Current.Name; Type=$_.Current.ControlType.ProgrammaticName; Bounds=$_.Current.BoundingRectangle.ToString() }
        } | ConvertTo-Json -Depth 4 | Set-Content (Join-Path $profile 'failure-tree.json') -Encoding UTF8
    }
    throw
} finally {
    Stop-Browser
    [WebLifecycleTest]::StopServer()
    @{ TestedAt=[DateTime]::UtcNow.ToString('o'); Executable=$ExecutablePath; Profile=$profile; Passed=($null -eq $failure); Failure=$failure; Checks=$checks.ToArray() } |
        ConvertTo-Json -Depth 5 | Set-Content (Join-Path $PSScriptRoot 'web-lifecycle-test-results.json') -Encoding UTF8
}
