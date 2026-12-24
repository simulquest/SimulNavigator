param([string]$ExecutablePath = '', [switch]$Persistent, [switch]$Media)

# Profil isolé et serveur local avec compteur de requêtes : aucun service externe.
# Les messages clavier éventuels ciblent uniquement la fenêtre du navigateur de test.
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
public static class BrowserTabsTest {
    static TcpListener server;
    static volatile bool stopped;
    static ConcurrentDictionary<string,int> requests = new ConcurrentDictionary<string,int>();
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr hwnd, uint message, IntPtr wparam, IntPtr lparam);
    [DllImport("user32.dll")] public static extern bool EnumChildWindows(IntPtr hwnd, EnumProc callback, IntPtr data);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassName(IntPtr hwnd, StringBuilder text, int max);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr hwnd, out RECT rect);
    [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr hwnd, out RECT rect);
    [DllImport("user32.dll")] static extern bool ScreenToClient(IntPtr hwnd, ref POINT pt);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern IntPtr FindWindow(string cls, string title);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint id);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr hwnd);
    struct POINT { public int X, Y; }
    struct RECT { public int Left, Top, Right, Bottom; }
    public static void ScrollDown(IntPtr hwnd) {
        RECT r; GetClientRect(hwnd, out r);
        PostMessage(hwnd,0x200,IntPtr.Zero,(IntPtr)(((r.Bottom*2/3)<<16)|(r.Right/2)));
        PostMessage(hwnd,0x20A,(IntPtr)(-360<<16),IntPtr.Zero);
    }
    public static void ScrollUp(IntPtr hwnd) {
        RECT r; GetClientRect(hwnd, out r);
        PostMessage(hwnd,0x200,IntPtr.Zero,(IntPtr)(((r.Bottom*2/3)<<16)|(r.Right/2)));
        PostMessage(hwnd,0x20A,(IntPtr)(360<<16),IntPtr.Zero);
    }
    public static void Hover(IntPtr hwnd, int x, int y) {
        var p=new POINT { X=x, Y=y };
        ScreenToClient(hwnd,ref p);
        PostMessage(hwnd,0x200,IntPtr.Zero,(IntPtr)((p.Y<<16)|p.X));
    }
    public static void ClickAt(IntPtr hwnd, int x, int y) {
        var p=new POINT { X=x, Y=y };
        ScreenToClient(hwnd,ref p);
        var point=(IntPtr)((p.Y<<16)|p.X);
        PostMessage(hwnd,0x200,IntPtr.Zero,point);
        PostMessage(hwnd,0x201,(IntPtr)1,point);
        PostMessage(hwnd,0x202,IntPtr.Zero,point);
    }
    public static IntPtr Popup(uint pid, string title) {
        var hwnd=FindWindow(null,title);
        uint owner; GetWindowThreadProcessId(hwnd,out owner);
        return owner==pid && IsWindowVisible(hwnd) ? hwnd : IntPtr.Zero;
    }
    public delegate bool EnumProc(IntPtr hwnd, IntPtr data);
    public static int Webviews(IntPtr hwnd) {
        int count=0;
        EnumChildWindows(hwnd, delegate(IntPtr child, IntPtr data) {
            var text=new StringBuilder(256); GetClassName(child,text,text.Capacity);
            if (text.ToString()=="WRY_WEBVIEW") count++;
            return true;
        }, IntPtr.Zero);
        return count;
    }
    public static int WebviewLeft(IntPtr hwnd) {
        int left=-1;
        EnumChildWindows(hwnd, delegate(IntPtr child, IntPtr data) {
            var text=new StringBuilder(256); GetClassName(child,text,text.Capacity);
            RECT rect;
            if (text.ToString()=="WRY_WEBVIEW" && GetWindowRect(child,out rect)) left=rect.Left;
            return true;
        }, IntPtr.Zero);
        return left;
    }
    public static int Count(string route) { int count; return requests.TryGetValue(route, out count) ? count : 0; }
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
                var route=line.Split(' ')[1];
                while (!String.IsNullOrEmpty(reader.ReadLine())) { }
                requests.AddOrUpdate(route,1,delegate(string key,int count) { return count+1; });
                if (route=="/slow") Thread.Sleep(1800);
                var html = route.StartsWith("/media")
                    ? "<!doctype html><meta charset=utf-8><title>Test média</title><h1>Test média</h1><script>"
                      + "async function probe(){try{"
                      + "const stream=await navigator.mediaDevices.getUserMedia({audio:true,video:true});"
                      + "stream.getTracks().forEach(t=>t.stop());"
                      + "document.title='Media OK';"
                      + "}catch(e){document.title='Media '+e.name;}}"
                      + "probe();</script>"
                    : "<!doctype html><meta charset=utf-8><title>Test " + route + "</title><h1>" + route + "</h1><a href='/a2'>Suivante</a><button onclick=\"window.open('/popup-target','_blank')\">Ouvrir une autre page</button>";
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
$profile = Join-Path $env:TEMP ('browser-tabs-test-' + [guid]::NewGuid())
$null = New-Item -ItemType Directory -Path $profile
$baseUrl = 'http://127.0.0.1:' + [BrowserTabsTest]::StartServer()
$tabsFile = Join-Path $profile 'tabs.json'
$clip = Join-Path $profile 'Vidéo locale.mp4'
if ($Media) { Copy-Item (Join-Path $PSScriptRoot 'test-video.mp4') $clip }
@{
    tabs = @(
        @{ id=1; title='Accueil'; url=''; group_id=0 },
        @{ id=2; title='Page A'; url="$baseUrl/a"; group_id=1 },
        @{ id=3; title='Page B'; url="$baseUrl/b"; group_id=1 },
        @{ id=4; title='Page lente'; url="$baseUrl/slow"; group_id=0 }
        if ($Media) { @{ id=5; title='Test MP4'; url=([uri]$clip).AbsoluteUri; group_id=0 } }
    )
    groups = @(@{ id=1; name='Lecture'; collapsed=$true })
    ungrouped_collapsed = $false
} | ConvertTo-Json -Depth 5 | Set-Content $tabsFile -Encoding ASCII
@{hide_on_sites=$false; hide_on_videos=$false; persistent_tabs=$Persistent.IsPresent} |
    ConvertTo-Json | Set-Content (Join-Path $profile 'preferences.json') -Encoding ASCII
$checks = [System.Collections.Generic.List[string]]::new()

function Find-Control([string]$Name) {
    $condition = [System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::NameProperty,$Name)
    $script:root.FindFirst([System.Windows.Automation.TreeScope]::Descendants,$condition)
}
function Click([string]$Name) {
    $control = Find-Control $Name
    $deadline = [DateTime]::UtcNow.AddSeconds(10)
    while ((!$control -or !$control.Current.IsEnabled) -and [DateTime]::UtcNow -lt $deadline) {
        Start-Sleep -Milliseconds 120
        $control = Find-Control $Name
    }
    if (!$control -or !$control.Current.IsEnabled) { throw "Contrôle absent ou désactivé : $Name" }
    $control.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
}
function Click-Pointer([string]$Name) {
    $control = Find-Control $Name
    $deadline = [DateTime]::UtcNow.AddSeconds(10)
    while ((!$control -or !$control.Current.IsEnabled) -and [DateTime]::UtcNow -lt $deadline) {
        Start-Sleep -Milliseconds 120
        $control = Find-Control $Name
    }
    if (!$control -or !$control.Current.IsEnabled) { throw "Contrôle absent ou désactivé : $Name" }
    $rect = $control.Current.BoundingRectangle
    [BrowserTabsTest]::ClickAt($script:window, [int](($rect.Left + $rect.Right) / 2), [int](($rect.Top + $rect.Bottom) / 2))
}
function Set-Value([string]$Name, [string]$Value) {
    (Find-Control $Name).GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).SetValue($Value)
}
function Saved-Tabs { Get-Content $tabsFile -Raw -Encoding UTF8 | ConvertFrom-Json }
function Saved-Preferences { Get-Content (Join-Path $profile 'preferences.json') -Raw -Encoding UTF8 | ConvertFrom-Json }
function Wait-Check([string]$Name, [scriptblock]$Check, [int]$Timeout=25) {
    $deadline = [DateTime]::UtcNow.AddSeconds($Timeout)
    do {
        $script:process.Refresh()
        if ($script:process.HasExited) { throw "Navigateur arrêté : $($script:stderr.Result)" }
        if (& $Check) { $checks.Add($Name); Write-Host "OK : $Name"; return }
        Start-Sleep -Milliseconds 120
    } while ([DateTime]::UtcNow -lt $deadline)
    throw "Échec : $Name (titre : $($script:process.MainWindowTitle), diagnostics : $profile)"
}
function Wait-Page([string]$Route) {
    Wait-Check "Page $Route chargée" { $script:process.MainWindowTitle -eq "Test $Route — SimulNavigator" -and (Saved-Tabs).tabs.title -contains "Test $Route" }
}
function Click-Setting([string]$SettingLabel) {
    Wait-Check "Réglage visible : $SettingLabel" {
        if (Find-Control $SettingLabel) { return $true }
        [BrowserTabsTest]::ScrollDown($script:window)
        return $false
    }
    Click $SettingLabel
}
function Navigate([string]$Route) {
    $address = Find-Control 'Recherche ou adresse web'
    $address.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).SetValue("$baseUrl$Route")
    $address.SetFocus()
    $null = [BrowserTabsTest]::PostMessage($script:window,0x100,[IntPtr]13,[IntPtr]0x001C0001)
    $null = [BrowserTabsTest]::PostMessage($script:window,0x101,[IntPtr]13,[IntPtr]0xC01C0001)
}
function Start-Browser {
    $info = New-Object System.Diagnostics.ProcessStartInfo
    $info.FileName=$ExecutablePath; $info.UseShellExecute=$false; $info.CreateNoWindow=$true
    $info.EnvironmentVariables['SIMUL_NAVIGATOR_DATA_DIR']=$profile
    $info.EnvironmentVariables['WEBVIEW2_USER_DATA_FOLDER']=$profile
    $info.EnvironmentVariables['SIMUL_NAVIGATOR_FAKE_MEDIA_DEVICE']='1'
    $info.RedirectStandardError=$true
    $script:process=[System.Diagnostics.Process]::Start($info)
    $script:stderr=$script:process.StandardError.ReadToEndAsync()
    Wait-Check 'Accueil initialisé sans charger les onglets sauvegardés' { $script:process.MainWindowHandle -ne 0 -and $script:process.MainWindowTitle -like 'Accueil*' } -Timeout 90
    $script:window=$script:process.MainWindowHandle
    $script:root=[System.Windows.Automation.AutomationElement]::FromHandle($script:window)
    Wait-Check 'Accueil sans WebView2 avant la première navigation' { [BrowserTabsTest]::Webviews($script:window) -eq 0 }
}
function Stop-Browser {
    if ($script:process -and !$script:process.HasExited) {
        $null=$script:process.CloseMainWindow()
        if (!$script:process.WaitForExit(10000)) { Stop-Process -Id $script:process.Id }
    }
    if ($script:stderr) { $script:stderr.GetAwaiter().GetResult() | Add-Content (Join-Path $profile 'stderr.txt') -Encoding UTF8 }
}

try {
    Start-Browser
    Wait-Check 'Panneau positionné à gauche de la fenêtre' { (Find-Control '+ Catégorie').Current.BoundingRectangle.Left -lt $script:root.Current.BoundingRectangle.Left + $script:root.Current.BoundingRectangle.Width / 3 }
    Wait-Check 'Catégorie restaurée repliée et titres masqués' { $null -ne (Find-Control 'Déplier Lecture') -and $null -eq (Find-Control "Ouvrir l'onglet Page A") }
    $tabCount = (Saved-Tabs).tabs.Count
    Click-Pointer "Masquer les onglets ($tabCount)"
    Wait-Check 'Barre des onglets pliable depuis le bouton près de Retour' {
        $null -ne (Find-Control "Afficher les onglets ($tabCount)") -and $null -eq (Find-Control '+ Catégorie')
    }
    Click-Pointer "Afficher les onglets ($tabCount)"
    Wait-Check 'Barre des onglets réaffichée depuis le bouton près de Retour' {
        $null -ne (Find-Control "Masquer les onglets ($tabCount)") -and $null -ne (Find-Control '+ Catégorie')
    }
    if ([BrowserTabsTest]::Count('/a') -ne 0 -or [BrowserTabsTest]::Count('/b') -ne 0) { throw 'Chargement automatique interdit au démarrage' }
    Click 'Déplier Lecture'
    Wait-Check 'Déplier affiche les noms sans charger les pages' { $null -ne (Find-Control "Ouvrir l'onglet Page A") -and [BrowserTabsTest]::Count('/a') -eq 0 -and [BrowserTabsTest]::Count('/b') -eq 0 }
    Click "Ouvrir l'onglet Page A"; Wait-Page '/a'
    Wait-Check 'Une seule WebView2 créée à la première navigation' { [BrowserTabsTest]::Webviews($script:window) -eq 1 }
    Wait-Check 'Panneau Slint ne chevauche pas la page native' { (Find-Control '+ Catégorie').Current.BoundingRectangle.Right -le [BrowserTabsTest]::WebviewLeft($script:window) }
    Wait-Check 'Seule la page sélectionnée est demandée' { [BrowserTabsTest]::Count('/a') -eq 1 -and [BrowserTabsTest]::Count('/b') -eq 0 }
    Click 'Historique'
    Wait-Check 'Action Ouvrir de l historique compacte, icône seule et alignée à droite' {
        $control = Find-Control "Ouvrir $baseUrl/a"
        if (!$control) { return $false }
        $rect = $control.Current.BoundingRectangle
        $windowRect = $script:root.Current.BoundingRectangle
        $scale = [BrowserTabsTest]::GetDpiForWindow($script:window) / 96.0
        [math]::Abs($rect.Width - 30 * $scale) -le 4 * $scale -and [math]::Abs($rect.Width - $rect.Height) -le 4 * $scale -and $rect.Right -gt $windowRect.Left + $windowRect.Width * 0.66
    }
    Click 'Téléchargements'
    Wait-Check 'Action Ouvrir le dossier compacte, icône seule et alignée à droite' {
        $control = Find-Control 'Ouvrir le dossier'
        if (!$control) { return $false }
        $rect = $control.Current.BoundingRectangle
        $windowRect = $script:root.Current.BoundingRectangle
        $scale = [BrowserTabsTest]::GetDpiForWindow($script:window) / 96.0
        [math]::Abs($rect.Width - 30 * $scale) -le 4 * $scale -and [math]::Abs($rect.Width - $rect.Height) -le 4 * $scale -and $rect.Right -gt $windowRect.Left + $windowRect.Width * 0.66
    }
    Click 'Navigateur'
    Wait-Check 'Retour à la page active après vérification des actions compactes' { $script:process.MainWindowTitle -eq 'Test /a — SimulNavigator' }
    if ($Media) {
        Click "Ouvrir l'onglet Test MP4"
        Wait-Check 'Mini lecteur du MP4 local et contrôles accessibles' {
            $script:process.MainWindowTitle -notlike '*Chargement…*' -and (Find-Control 'Position de lecture') -and (Find-Control 'Volume du média') -and (Find-Control 'Masquer le mini lecteur')
        }
        Wait-Check 'Titre de la vidéo actualisé dans les métadonnées' {
            ((Saved-Tabs).tabs | Where-Object id -eq 5).title -ne 'Test MP4'
        }
        Click 'Vitesse de lecture : 1× (changer)'
        Wait-Check 'Vitesse confirmée par le média HTML5' { $null -ne (Find-Control 'Vitesse de lecture : 1,25× (changer)') }
        Click 'Couper le son'
        Wait-Check 'Son coupé dans le document' { $null -ne (Find-Control 'Réactiver le son') }
        if (Find-Control 'Lire la vidéo') { Click 'Lire la vidéo' }
        Wait-Check 'Lecture du fichier local' { $null -ne (Find-Control 'Mettre la vidéo en pause') }
        Click 'Mettre la vidéo en pause'
        Wait-Check 'Pause confirmée par le lecteur' { $null -ne (Find-Control 'Lire la vidéo') }
        Click 'Masquer le mini lecteur'
        Wait-Check 'Fermeture de la barre' { $null -eq (Find-Control 'Masquer le mini lecteur') }
        Click "Ouvrir l'onglet Test /a"; Wait-Page '/a'
        Wait-Check 'Retour sans persistance : une seule vue et page rechargée' {
            [BrowserTabsTest]::Webviews($script:window) -eq 1 -and [BrowserTabsTest]::Count('/a') -eq 2
        }
        Navigate '/media'
        Wait-Check 'Micro et caméra refusés quand le réglage est désactivé' {
            $script:process.MainWindowTitle -eq 'Media NotAllowedError — SimulNavigator'
        }
        Click 'Settings'
        Wait-Check "Barre d'adresse remplacée par la recherche de paramètres" {
            $null -ne (Find-Control 'Rechercher un paramètre') -and $null -eq (Find-Control 'Recherche ou adresse web')
        }
        Click-Pointer 'Autorisations'
        Wait-Check 'Section Autorisations ouverte au clic' {
            $null -ne (Find-Control 'Activez les accès souhaités puis cliquez sur « Enregistrer ». Le bouton ci-dessous active immédiatement le micro et la caméra. Les sites demandant un accès activé sont alors autorisés. SimulNavigator étant une application de bureau classique, Windows ne la liste pas parmi les applications individuelles : activez « Laisser les applications de bureau accéder au microphone » (ou à la caméra) en bas de Confidentialité et sécurité → Microphone (ou Caméra).')
        }
        Click-Setting 'Autoriser le micro et la caméra'
        Wait-Check 'Microphone et caméra enregistrés, partage écran toujours désactivé' {
            $prefs = Saved-Preferences
            $prefs.allow_microphone -and $prefs.allow_camera -and !$prefs.allow_display_capture
        }
        Click "Onglets ($tabCount)"
        Wait-Check 'Retour au navigateur après activation des autorisations' { $null -ne (Find-Control 'Recherche ou adresse web') }
        Navigate '/media?ok=1'
        Wait-Check 'Micro et caméra autorisés pour le site après activation' {
            $script:process.MainWindowTitle -eq 'Media OK — SimulNavigator'
        }
        Click 'Settings'
        Wait-Check "Barre d'adresse remplacée par la recherche de paramètres après le test média" {
            $null -ne (Find-Control 'Rechercher un paramètre') -and $null -eq (Find-Control 'Recherche ou adresse web')
        }
        # Via la recherche de parametres : « ocean » mene a la section Apparence.
        Set-Value 'Rechercher un paramètre' 'océan'
        Wait-Check 'Suggestion Apparence pour océan' { $null -ne (Find-Control 'Thème de couleur') }
        Click 'Thème de couleur'
        for ($i = 0; $i -lt 12; $i++) { [BrowserTabsTest]::ScrollUp($script:window); Start-Sleep -Milliseconds 60 }
        Click-Setting 'Océan'
        Wait-Check 'Palette Océan enregistrée' { (Saved-Preferences).theme_index -eq 2 }
        Set-Value 'Rechercher un paramètre' 'interface légère'
        Wait-Check 'Suggestion de recherche du réglage ciblé' {
            $row = Find-Control "Interface légère (moins d'effets et d'animations)"
            $row -ne $null -and $row.Current.BoundingRectangle.Top -lt (Find-Control "Interface légère (moins d'effets et d'animations)").Current.BoundingRectangle.Top + 400
        }
        Click "Interface légère (moins d'effets et d'animations)"
        Wait-Check 'Réglage ciblé et focalisé après la suggestion' {
            $target = Find-Control "Interface légère (moins d'effets et d'animations)"
            $target -ne $null -and $target.Current.HasKeyboardFocus
        }
        Click-Pointer 'Masquer la navigation des réglages'
        Wait-Check 'Navigation latérale des réglages masquable' {
            $null -eq (Find-Control 'Général') -and $null -ne (Find-Control 'Afficher la navigation des réglages')
        }
        Click-Pointer 'Afficher la navigation des réglages'
        Wait-Check 'Navigation latérale des réglages réaffichée' {
            $null -ne (Find-Control 'Général') -and $null -eq (Find-Control 'Afficher la navigation des réglages')
        }
        return
    }
    if ($Persistent) {
        Click "Ouvrir l'onglet Page B"; Wait-Page '/b'
        Click "Ouvrir l'onglet Test /a"; Wait-Page '/a'
        Wait-Check 'Deux contrôleurs, une seule requête par page' {
            [BrowserTabsTest]::Webviews($script:window) -eq 2 -and [BrowserTabsTest]::Count('/a') -eq 1 -and [BrowserTabsTest]::Count('/b') -eq 1
        }
        $row = (Find-Control "Ouvrir l'onglet Test /a").Current.BoundingRectangle
        Write-Host "Ligne survolée : $row"
        # Sur le bureau éphémère, le curseur physique doit rester dans la fenêtre
        # pour que TrackMouseEvent n'émette pas immédiatement WM_MOUSELEAVE.
        if ($env:RUNNER_ENVIRONMENT -eq 'github-hosted') {
            $moved = [BrowserTabsTest]::SetCursorPos($row.Left + 15, $row.Top + 10)
            Write-Host "Positionnement du curseur : $moved"
        }
        [BrowserTabsTest]::Hover($script:window, $row.Left + 15, $row.Top + 10)
        Wait-Check 'Aperçu à droite de la ligne avec capture disponible' {
            $popup = [BrowserTabsTest]::Popup($script:process.Id, "Aperçu de l'onglet")
            if ($popup -eq [IntPtr]::Zero) { return $false }
            $preview = [System.Windows.Automation.AutomationElement]::FromHandle($popup)
            $empty = [System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::NameProperty,'Aucun aperçu pour le moment')
            $title = [System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::NameProperty,'Aperçu : Test /a')
            $preview.Current.BoundingRectangle.Left -gt $row.Right -and $preview.FindFirst([System.Windows.Automation.TreeScope]::Descendants,$title) -and !$preview.FindFirst([System.Windows.Automation.TreeScope]::Descendants,$empty)
        }
        Start-Sleep -Milliseconds 600
        if ([BrowserTabsTest]::Popup($script:process.Id, "Aperçu de l'onglet") -eq [IntPtr]::Zero) { throw 'Aperçu fermé pendant le survol' }
        if ($env:RUNNER_ENVIRONMENT -eq 'github-hosted') {
            $null = [BrowserTabsTest]::SetCursorPos($row.Left, $script:root.Current.BoundingRectangle.Top + 10)
        }
        $null = [BrowserTabsTest]::PostMessage($script:window,0x200,[IntPtr]::Zero,[IntPtr]::Zero)
        Wait-Check 'Aperçu fermé en quittant la ligne' { [BrowserTabsTest]::Popup($script:process.Id, "Aperçu de l'onglet") -eq [IntPtr]::Zero }
        Click "Fermer l'onglet Test /b"
        Wait-Check 'Fermeture du contrôleur inactif sans rechargement' {
            [BrowserTabsTest]::Webviews($script:window) -eq 1 -and [BrowserTabsTest]::Count('/a') -eq 1
        }
        $address = Find-Control 'Recherche ou adresse web'
        $value = $address.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern)
        $value.SetValue('')
        $rect = $address.Current.BoundingRectangle
        [BrowserTabsTest]::ClickAt($script:window, $rect.Left + 12, $rect.Top + 14)
        Wait-Check 'Focus clavier sur la barre' { $address.Current.HasKeyboardFocus }
        # T correspond au titre « Test /a ». Envoyer la touche au HWND du test.
        $null = [BrowserTabsTest]::PostMessage($script:window,0x100,[IntPtr]0x54,[IntPtr]0x00140001)
        # Laisser TranslateMessage produire WM_CHAR avant WM_KEYUP.
        Start-Sleep -Milliseconds 90
        $null = [BrowserTabsTest]::PostMessage($script:window,0x101,[IntPtr]0x54,[IntPtr]0xC0140001)
        Wait-Check "Saisie dans la barre d'adresse" { $value.Current.Value -eq 't' }
        Wait-Check 'Suggestions sous le champ de saisie' {
            $popup = [BrowserTabsTest]::Popup($script:process.Id, 'Suggestions')
            if ($popup -eq [IntPtr]::Zero) { return $false }
            $list = [System.Windows.Automation.AutomationElement]::FromHandle($popup).Current.BoundingRectangle
            $field = $address.Current.BoundingRectangle
            $list.Top -gt $field.Bottom -and $list.Left -le $field.Left -and $list.Right -ge $field.Right
        }
        return
    }
    Navigate '/a2'; Wait-Page '/a2'
    Click "Ouvrir l'onglet Page B"; Wait-Page '/b'
    Wait-Check 'Une seule WebView2 reste chargée' { [BrowserTabsTest]::Webviews($script:window) -eq 1 }
    Wait-Check 'Le second onglet possède son propre historique' { !(Find-Control 'Retour (Alt+←)').Current.IsEnabled }
    Click "Ouvrir l'onglet Test /a2"; Wait-Page '/a2'
    Click 'Retour (Alt+←)'; Wait-Page '/a'
    Wait-Check 'Retour indépendant du premier onglet' { ((Saved-Tabs).tabs | Where-Object id -eq 3).url -eq "$baseUrl/b" }
    $beforeA = [BrowserTabsTest]::Count('/a')
    Click 'Replier Lecture'
    Wait-Check 'Replier conserve la page active sans nouveau chargement' { $null -ne (Find-Control 'Déplier Lecture') -and $script:process.MainWindowTitle -eq 'Test /a — SimulNavigator' -and [BrowserTabsTest]::Count('/a') -eq $beforeA }
    Click 'Déplier Lecture'
    Click '+ Catégorie'
    Set-Value 'Nom de la catégorie' 'Travail'
    Click 'Créer la catégorie'
    Wait-Check 'Création de catégorie sauvegardée' { (Saved-Tabs).groups.name -contains 'Travail' }
    Click "Ranger l'onglet actif dans Travail"
    Wait-Check 'Onglet actif déplacé sans rechargement' { ((Saved-Tabs).tabs | Where-Object id -eq 2).group_id -eq 2 -and [BrowserTabsTest]::Count('/a') -eq $beforeA }
    Click 'Renommer Travail'
    Set-Value 'Nom de la catégorie' 'Études'
    Click 'Renommer la catégorie'
    Wait-Check 'Renommage Unicode sauvegardé' { (Saved-Tabs).groups.name -contains 'Études' }
    Click 'Supprimer la catégorie Études'
    Wait-Check 'Suppression de catégorie conserve ses onglets' { ((Saved-Tabs).tabs | Where-Object id -eq 2).group_id -eq 0 -and (Saved-Tabs).tabs.Count -eq 4 }
    Click "Ouvrir l'onglet Test /a"; Wait-Page '/a'
    Click "Ouvrir l'onglet Test /slow"
    Click "Ouvrir l'onglet Test /b"; Wait-Page '/b'
    # Laisser finir la réponse retardée du serveur : elle ne doit pas écraser l'onglet B.
    Start-Sleep -Milliseconds 2200
    Wait-Check 'Changement rapide ignore les événements de l ancienne page' { $script:process.MainWindowTitle -eq 'Test /b — SimulNavigator' -and ((Saved-Tabs).tabs | Where-Object id -eq 3).url -eq "$baseUrl/b" }
    Click 'Replier Lecture'
    $beforeRestartA=[BrowserTabsTest]::Count('/a'); $beforeRestartB=[BrowserTabsTest]::Count('/b')
    Stop-Browser
    Start-Browser
    Wait-Check 'Redémarrage préserve titres et catégories sans accès réseau' { $null -ne (Find-Control 'Déplier Lecture') -and [BrowserTabsTest]::Count('/a') -eq $beforeRestartA -and [BrowserTabsTest]::Count('/b') -eq $beforeRestartB }
    Click 'Déplier Lecture'
    Click "Ouvrir l'onglet Test /b"; Wait-Page '/b'
    Wait-Check 'Réouverture charge seulement après le clic' { [BrowserTabsTest]::Count('/b') -eq $beforeRestartB + 1 }
    Wait-Check 'Bouton de nouvelle fenêtre accessible dans la page' { $null -ne (Find-Control 'Ouvrir une autre page') }
    $beforePopupCount=(Saved-Tabs).tabs.Count
    Click 'Ouvrir une autre page'
    Wait-Check 'Nouvelle fenêtre convertie en onglet non chargé' { (Saved-Tabs).tabs.Count -eq $beforePopupCount + 1 -and [BrowserTabsTest]::Count('/popup-target') -eq 0 -and $script:process.MainWindowTitle -eq 'Test /b — SimulNavigator' }
    Click "Fermer l'onglet 127.0.0.1"
    Wait-Check 'Fermer un onglet inactif ne recharge pas la page active' { (Saved-Tabs).tabs.Count -eq $beforePopupCount -and [BrowserTabsTest]::Count('/b') -eq $beforeRestartB + 1 }
    $metadata=Get-Content $tabsFile -Raw -Encoding UTF8
    Wait-Check 'Sauvegarde limitée aux métadonnées' { $metadata -notmatch 'navigation|active|<html|document' }
    [PSCustomObject]@{ TestedAt=(Get-Date).ToString('o'); Executable=$ExecutablePath; Profile=$profile; Checks=$checks.ToArray() } |
        ConvertTo-Json -Depth 4 | Set-Content (Join-Path $PSScriptRoot 'browser-tabs-test-results.json') -Encoding UTF8
} catch {
    if ($script:root) {
        Write-Host (Get-Content $tabsFile -Raw)
        Write-Host "Windows Media Foundation : $(Test-Path $env:WINDIR\System32\mfplat.dll)"
        $script:root.FindAll([System.Windows.Automation.TreeScope]::Descendants,[System.Windows.Automation.Condition]::TrueCondition) | ForEach-Object {
            if ($_.Current.Name) { Write-Host $_.Current.Name }
            [PSCustomObject]@{ Name=$_.Current.Name; Type=$_.Current.ControlType.ProgrammaticName; Bounds=$_.Current.BoundingRectangle.ToString() }
        } | ConvertTo-Json -Depth 3 | Set-Content (Join-Path $profile 'failure-tree.json') -Encoding UTF8
    }
    throw
} finally {
    Stop-Browser
    [BrowserTabsTest]::StopServer()
}
