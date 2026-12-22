param([string]$ExecutablePath = '')

# Serveur local intégré, profil isolé, messages clavier ciblés uniquement vers la fenêtre de test.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type @'
using System;
using System.IO;
using System.Net;
using System.Net.Sockets;
using System.Text;
using System.Threading;
using System.Runtime.InteropServices;
public static class DownloadsHistoryTest {
    static TcpListener server;
    static volatile bool stopped;
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr hwnd, uint message, IntPtr wparam, IntPtr lparam);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool EnumChildWindows(IntPtr hwnd, EnumProc callback, IntPtr data);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassName(IntPtr hwnd, StringBuilder text, int max);
    public delegate bool EnumProc(IntPtr hwnd, IntPtr data);
    public static IntPtr Webview(IntPtr hwnd) {
        IntPtr result=IntPtr.Zero;
        EnumChildWindows(hwnd, delegate(IntPtr child, IntPtr data) {
            var text=new StringBuilder(256); GetClassName(child,text,text.Capacity);
            if (text.ToString()=="WRY_WEBVIEW") result=child;
            return true;
        }, IntPtr.Zero);
        return result;
    }
    [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr hwnd,out RECT rect);
    struct RECT { public int Left,Top,Right,Bottom; }
    public static void ScrollDown(IntPtr hwnd) {
        RECT rect; GetClientRect(hwnd,out rect);
        int point=((rect.Bottom*2/3)<<16)|(rect.Right/2);
        PostMessage(hwnd,0x200,IntPtr.Zero,(IntPtr)point);
        PostMessage(hwnd,0x20A,(IntPtr)(-360<<16),IntPtr.Zero);
    }
    public static int StartServer() {
        stopped=false; server=new TcpListener(IPAddress.Loopback,0); server.Start();
        var thread=new Thread(delegate() {
            while (!stopped) {
                try {
                    var client=server.AcceptTcpClient();
                    ThreadPool.QueueUserWorkItem(delegate(object state) { Serve((TcpClient)state); }, client);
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
                var line=reader.ReadLine();
                if (line==null) return;
                var route=line.Split(' ')[1];
                while (!String.IsNullOrEmpty(reader.ReadLine())) { }
                bool download=route.StartsWith("/download/");
                bool unknown=route.EndsWith("unknown");
                int size=unknown ? 1048576 : 4194304;
                var body=Encoding.UTF8.GetBytes("<!doctype html><meta charset=utf-8><title>Test " + route + "</title><h1>" + route + "</h1>");
                var header="HTTP/1.1 200 OK\r\nConnection: close\r\nCache-Control: no-store\r\nContent-Type: " + (download ? "application/octet-stream" : "text/html; charset=utf-8") + "\r\n";
                if (download) header += "Content-Disposition: attachment; filename=\"" + (unknown ? "inconnu.txt" : route.EndsWith("cancel") ? "annuler.txt" : "rapport.txt") + "\"\r\n";
                if (!unknown) header += "Content-Length: " + (download ? size : body.Length) + "\r\n";
                else header += "Transfer-Encoding: chunked\r\n";
                var headers=Encoding.ASCII.GetBytes(header+"\r\n");
                stream.Write(headers,0,headers.Length);
                if (!download) { stream.Write(body,0,body.Length); return; }
                var chunk=Encoding.ASCII.GetBytes(new string('x',32768));
                for (int sent=0;sent<size;sent+=chunk.Length) {
                    int length=Math.Min(chunk.Length,size-sent);
                    if (unknown) {
                        var prefix=Encoding.ASCII.GetBytes(length.ToString("X")+"\r\n"); stream.Write(prefix,0,prefix.Length);
                    }
                    stream.Write(chunk,0,length);
                    if (unknown) stream.Write(new byte[] {13,10},0,2);
                    // Garder l'état « taille inconnue » observable même sur un poste chargé.
                    // Dépasser 10 secondes pour couvrir l'exclusion des transferts de la suspension.
                    stream.Flush(); Thread.Sleep(unknown ? 400 : 120);
                }
                if (unknown) { var end=Encoding.ASCII.GetBytes("0\r\n\r\n"); stream.Write(end,0,end.Length); stream.Flush(); }
            }
        } catch (IOException) { } catch (SocketException) { } // Annulation volontaire du transfert.
    }
    public static void StopServer() { stopped=true; if (server!=null) server.Stop(); }
}
'@

if (!$ExecutablePath) { $ExecutablePath = Join-Path $PSScriptRoot '..\target\debug\SimulNavigator.exe' }
$ExecutablePath = (Resolve-Path $ExecutablePath).Path
$profile = Join-Path 'C:\Windows\Temp\opencode' ('downloads-history-test-' + [guid]::NewGuid())
$destination = Join-Path $profile 'fichiers été'
$nextDestination = Join-Path $profile 'autre dossier'
$null = New-Item -ItemType Directory -Path $profile
# Anciennes préférences : les nouveaux champs doivent recevoir leurs valeurs par défaut.
'{"hide_on_sites":false,"hide_on_videos":false}' | Set-Content (Join-Path $profile 'preferences.json') -Encoding ASCII
$baseUrl = 'http://127.0.0.1:' + [DownloadsHistoryTest]::StartServer()
$checks = [System.Collections.Generic.List[string]]::new()

function Find-Control([string]$Name) {
    $script:process.Refresh()
    $script:root = [System.Windows.Automation.AutomationElement]::FromHandle($script:process.MainWindowHandle)
    $condition = [System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::NameProperty, $Name)
    $script:root.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $condition)
}
function Find-Match([string]$Pattern) {
    foreach ($control in $script:root.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)) {
        if ($control.Current.Name -like $Pattern) { return $control }
    }
}
function Click([string]$Name) {
    if ($Name -eq 'Enregistrer') {
        Wait-Check 'Bouton Enregistrer visible après défilement' { if ($null -ne (Find-Control $Name)) { return $true }; [DownloadsHistoryTest]::ScrollDown($script:window); return $false }
    }
    Wait-Check "Contrôle disponible : $Name" { $control = Find-Control $Name; $control -and $control.Current.IsEnabled }
    $control = Find-Control $Name
    if (!$control -or !$control.Current.IsEnabled) { throw "Contrôle absent ou désactivé : $Name" }
    $control.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
}
function Open-Downloads {
    (Find-Match 'Téléchargements*').GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
    Wait-Check 'Panneau téléchargements disponible après activation' { $null -ne (Find-Control 'Dossier des téléchargements') }
}
function Set-Value([string]$Name, [string]$Value) {
    (Find-Control $Name).GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).SetValue($Value)
}
function Get-Value([string]$Name) {
    (Find-Control $Name).GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).Current.Value
}
function Wait-Check([string]$CheckName, [scriptblock]$Check, [int]$Timeout = 25) {
    $deadline = [DateTime]::UtcNow.AddSeconds($Timeout)
    do {
        $script:process.Refresh()
        if ($script:window) { $null=[DownloadsHistoryTest]::PostMessage($script:window,0x200,[IntPtr]::Zero,[IntPtr]::Zero) }
        if ($script:process.HasExited) { throw "Navigateur arrêté : $($script:stderr.Result)" }
        if (& $Check) { $checks.Add($CheckName); Write-Host "OK : $CheckName"; return }
        Start-Sleep -Milliseconds 120
    } while ([DateTime]::UtcNow -lt $deadline)
    if ($script:root) {
        $script:root.FindAll([System.Windows.Automation.TreeScope]::Descendants,[System.Windows.Automation.Condition]::TrueCondition) | ForEach-Object {
            [PSCustomObject]@{ Name=$_.Current.Name; Type=$_.Current.ControlType.ProgrammaticName; Bounds=$_.Current.BoundingRectangle.ToString() }
        } | ConvertTo-Json -Depth 3 | Set-Content (Join-Path $profile 'failure-tree.json') -Encoding UTF8
    }
    throw "Échec : $CheckName (diagnostics : $profile)"
}
function Navigate([string]$Route) {
    Click 'Navigateur'
    $address = Find-Control 'Recherche ou adresse web'
    $address.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).SetValue("$baseUrl$Route")
    $address.SetFocus()
    $null = [DownloadsHistoryTest]::PostMessage($script:window, 0x100, [IntPtr]13, [IntPtr]0x001C0001)
    $null = [DownloadsHistoryTest]::PostMessage($script:window, 0x101, [IntPtr]13, [IntPtr]0xC01C0001)
}
function Wait-Page([string]$Route) {
    # La première validation inclut maintenant l'initialisation WebView2 à froid.
    Wait-Check "Page $Route chargée" { $script:process.MainWindowTitle -eq "Test $Route — Mini Navigator" } -Timeout 90
}
function Start-Browser {
    $info = New-Object System.Diagnostics.ProcessStartInfo
    $info.FileName = $ExecutablePath; $info.UseShellExecute = $false; $info.CreateNoWindow = $true
    $info.EnvironmentVariables['MINI_NAVIGATOR_DATA_DIR'] = $profile
    $info.EnvironmentVariables['WEBVIEW2_USER_DATA_FOLDER'] = $profile
    $info.RedirectStandardError = $true
    $script:process = [System.Diagnostics.Process]::Start($info)
    $script:stderr = $script:process.StandardError.ReadToEndAsync()
    Wait-Check 'Fenêtre initialisée' { $script:process.MainWindowHandle -ne 0 -and $script:process.MainWindowTitle -like 'Accueil*' } -Timeout 90
    $script:window = $script:process.MainWindowHandle
    $script:root = [System.Windows.Automation.AutomationElement]::FromHandle($script:window)
    Wait-Check 'Accueil sans WebView avant navigation' { [DownloadsHistoryTest]::Webview($script:window) -eq [IntPtr]::Zero }
}
function Stop-Browser {
    if ($script:process -and !$script:process.HasExited) {
        $null = $script:process.CloseMainWindow()
        if (!$script:process.WaitForExit(10000)) { Stop-Process -Id $script:process.Id }
    }
    if ($script:stderr) { $script:stderr.GetAwaiter().GetResult() | Add-Content (Join-Path $profile 'stderr.txt') -Encoding UTF8 }
}

try {
    Start-Browser
    Open-Downloads
    Set-Value 'Dossier des téléchargements' $destination
    Click 'Enregistrer le dossier'
    Wait-Check 'Dossier préparé sans moteur web' { (Test-Path $destination) -and (Get-Content (Join-Path $profile 'preferences.json') -Raw -Encoding UTF8 | ConvertFrom-Json).download_directory -eq $destination }
    Click 'Parcourir…'
    $folderWindow = [System.Windows.Automation.AndCondition]::new(
        [System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::NameProperty, 'Dossier des téléchargements'),
        [System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::ControlTypeProperty, [System.Windows.Automation.ControlType]::Window))
    $script:initialDialog = $null
    Wait-Check 'Dialogue COM utilisable avant la première navigation' { $script:initialDialog = $script:root.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $folderWindow); $null -ne $script:initialDialog }
    $initialHandle = [IntPtr]$script:initialDialog.Current.NativeWindowHandle
    $null = [DownloadsHistoryTest]::PostMessage($initialHandle, 0x111, [IntPtr]2, [IntPtr]::Zero)
    Wait-Check 'Annulation du dialogue initial sans créer WebView2' { ![DownloadsHistoryTest]::IsWindowVisible($initialHandle) -and [DownloadsHistoryTest]::Webview($script:window) -eq [IntPtr]::Zero }
    Navigate '/avant'; Wait-Page '/avant'
    Wait-Check 'WebView créée après navigation' { [DownloadsHistoryTest]::Webview($script:window) -ne [IntPtr]::Zero }
    $historyFile = Join-Path $profile 'history.json'
    Wait-Check 'Historique actif par défaut' { (Test-Path $historyFile) -and (Get-Content $historyFile -Raw -Encoding UTF8 | ConvertFrom-Json).entries.url -contains "$baseUrl/avant" }
    Click 'Settings'
    Wait-Check 'Bouton de pause accessible dans les paramètres' { $null -ne (Find-Control "Mettre l'historique en pause") }
    Click "Mettre l'historique en pause"
    Wait-Check 'Pause immédiate et sauvegardée' { $null -ne (Find-Control "Activer l'historique") -and !(Get-Content (Join-Path $profile 'preferences.json') -Raw -Encoding UTF8 | ConvertFrom-Json).history_enabled }
    (Find-Control 'Suspendre les pages cachées après 10 secondes').GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern).Toggle()
    Click 'Enregistrer'
    Wait-Check 'Suspension activée pour tester les exceptions téléchargements' { (Get-Content (Join-Path $profile 'preferences.json') -Raw -Encoding UTF8 | ConvertFrom-Json).suspend_hidden_pages }
    $beforeHistory = Get-Content $historyFile -Raw -Encoding UTF8
    Navigate '/pendant'; Wait-Page '/pendant'
    Click 'Historique'
    Wait-Check 'Historique inchangé pendant la pause' { (Get-Content $historyFile -Raw -Encoding UTF8) -eq $beforeHistory -and $null -ne (Find-Match '*Historique en pause*') }
    Open-Downloads
    Wait-Check 'Onglet téléchargements et WebView masquée' { $null -ne (Find-Control 'Dossier des téléchargements') -and ![DownloadsHistoryTest]::IsWindowVisible([DownloadsHistoryTest]::Webview($script:window)) }
    Set-Value 'Dossier des téléchargements' $destination
    Click 'Enregistrer le dossier'
    Wait-Check 'Dossier Unicode créé et sauvegardé' { (Test-Path $destination) -and (Get-Content (Join-Path $profile 'preferences.json') -Raw -Encoding UTF8 | ConvertFrom-Json).download_directory -eq $destination }
    Click 'Parcourir…'
    $dialogCondition = [System.Windows.Automation.AndCondition]::new(
        [System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::NameProperty, 'Dossier des téléchargements'),
        [System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::ControlTypeProperty, [System.Windows.Automation.ControlType]::Window))
    $script:dialog = $null
    Wait-Check 'Sélecteur natif de dossier ouvert' {
        $script:dialog = $script:root.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $dialogCondition)
        $null -ne $script:dialog
    }
    # IDCANCEL : message ciblé au dialogue propriétaire, indépendant de la langue de Windows.
    $dialogHandle = [IntPtr]$script:dialog.Current.NativeWindowHandle
    $null = [DownloadsHistoryTest]::PostMessage($dialogHandle, 0x111, [IntPtr]2, [IntPtr]::Zero)
    Wait-Check 'Annulation du sélecteur préserve le dossier' { ![DownloadsHistoryTest]::IsWindowVisible($dialogHandle) -and (Get-Value 'Dossier des téléchargements') -eq $destination }
    Set-Value 'Dossier des téléchargements' 'dossier-relatif'
    Click 'Enregistrer le dossier'
    Wait-Check 'Dossier invalide refusé sans modifier la préférence' { (Get-Value 'Dossier des téléchargements') -eq $destination -and $null -ne (Find-Match 'Dossier inchangé*') }
    'préserver' | Set-Content (Join-Path $destination 'rapport.txt') -Encoding UTF8
    Navigate '/download/file'
    Wait-Check 'Compteur de transfert actif' { $null -ne (Find-Control 'Téléchargements (1)') }
    Open-Downloads
    Wait-Check 'Progression réelle affichée' { $null -ne (Find-Match 'rapport (1).txt : En cours*%*') }
    $initialProgress = (Find-Match 'rapport (1).txt : En cours*').Current.Name
    Wait-Check 'La progression évolue' { $entry = Find-Match 'rapport (1).txt : En cours*'; $entry -and $entry.Current.Name -ne $initialProgress }
    Set-Value 'Dossier des téléchargements' $nextDestination
    Click 'Enregistrer le dossier'
    Navigate '/ailleurs'; Wait-Page '/ailleurs'
    Open-Downloads
    Wait-Check 'Téléchargement terminé malgré navigation et changement de dossier' { $null -ne (Find-Control 'rapport (1).txt : Terminé · 4,0 Mo') -and (Get-Item (Join-Path $destination 'rapport (1).txt')).Length -eq 4194304 }
    Wait-Check 'Fichier existant préservé et transfert non déplacé' { (Get-Content (Join-Path $destination 'rapport.txt') -Raw -Encoding UTF8).Trim() -eq 'préserver' -and !(Test-Path (Join-Path $nextDestination 'rapport (1).txt')) }
    Navigate '/download/unknown'
    Wait-Check 'Nouveau transfert démarré' { $null -ne (Find-Control 'Téléchargements (1)') }
    Open-Downloads
    Wait-Check 'Taille inconnue indiquée sans faux pourcentage' { $null -ne (Find-Match 'inconnu.txt : En cours*taille inconnue') }
    Wait-Check 'Prochain téléchargement dans le nouveau dossier' { $null -ne (Find-Control 'inconnu.txt : Terminé · 1,0 Mo') -and (Get-Item (Join-Path $nextDestination 'inconnu.txt')).Length -eq 1048576 }
    Navigate '/download/cancel'
    Wait-Check 'Transfert à annuler démarré' { $null -ne (Find-Control 'Téléchargements (1)') }
    Open-Downloads
    Wait-Check 'Annulation accessible' { $null -ne (Find-Control 'Annuler annuler.txt') }
    Click 'Annuler annuler.txt'
    Wait-Check 'Téléchargement annulé' { $null -ne (Find-Control 'annuler.txt : Annulé') -and $null -eq (Find-Control 'Téléchargements (1)') }
    Stop-Browser
    Start-Browser
    Click 'Settings'
    Wait-Check 'Pause conservée après redémarrage' { $null -ne (Find-Control "Activer l'historique") }
    Navigate '/apres-redemarrage'; Wait-Page '/apres-redemarrage'
    Wait-Check 'Aucun enregistrement après redémarrage en pause' { (Get-Content $historyFile -Raw -Encoding UTF8) -eq $beforeHistory }
    Open-Downloads
    Wait-Check 'Dossier conservé et liste limitée à la session' { $null -ne (Find-Control 'Dossier des téléchargements') -and (Get-Value 'Dossier des téléchargements') -eq $nextDestination -and $null -ne (Find-Control 'Aucun téléchargement pour cette session.') }
    Click 'Settings'
    Wait-Check 'Bouton de reprise accessible dans les paramètres' { $null -ne (Find-Control "Activer l'historique") }
    Click "Activer l'historique"
    Navigate '/reprise'; Wait-Page '/reprise'
    Wait-Check 'Reprise sans ajout rétroactif des pages consultées en pause' {
        $urls = (Get-Content $historyFile -Raw -Encoding UTF8 | ConvertFrom-Json).entries.url
        $urls -contains "$baseUrl/avant" -and $urls -contains "$baseUrl/reprise" -and $urls.Count -eq 2
    }
    [PSCustomObject]@{ TestedAt=(Get-Date).ToString('o'); Executable=$ExecutablePath; Profile=$profile; Checks=$checks.ToArray() } |
        ConvertTo-Json -Depth 4 | Set-Content (Join-Path $PSScriptRoot 'downloads-history-test-results.json') -Encoding UTF8
} finally {
    Stop-Browser
    [DownloadsHistoryTest]::StopServer()
}
